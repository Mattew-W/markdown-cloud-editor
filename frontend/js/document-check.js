// 文档检查与预览共用 Marked 的分词结果，避免检查代码块中的公式。
function normalizeWithOffsets(source) {
  let text = '';
  const offsets = [];
  for (let i = 0; i < source.length; i += 1) {
    offsets.push(i);
    if (source[i] === '\r') {
      text += '\n';
      if (source[i + 1] === '\n') i += 1;
    } else {
      text += source[i];
    }
  }
  offsets.push(source.length);
  return { text, offsets };
}

function trailingCommaFix(json) {
  const commas = [];
  let inString = false;
  let escaped = false;
  for (let i = 0; i < json.length; i += 1) {
    const char = json[i];
    if (inString) {
      if (escaped) escaped = false;
      else if (char === '\\') escaped = true;
      else if (char === '"') inString = false;
    } else if (char === '"') {
      inString = true;
    } else if (char === ',' && /^\s*[}\]]/.test(json.slice(i + 1))) {
      commas.push(i);
    }
  }
  if (commas.length !== 1) return null;
  const index = commas[0];
  try {
    JSON.parse(json.slice(0, index) + json.slice(index + 1));
    return index;
  } catch {
    return null;
  }
}

export function checkDocument(source, marked, katex, jsonResults = null) {
  const { text, offsets } = normalizeWithOffsets(source);
  const results = [];
  const jsonBlocks = [];
  let checked = 0;
  let unlocated = 0;
  let truncated = false;

  function addResult(start, end, message, fix) {
    const originalStart = offsets[start];
    const originalEnd = offsets[end];
    results.push({
      start: originalStart,
      end: originalEnd,
      line: source.slice(0, originalStart).split(/\r\n|\r|\n/).length,
      message,
      fix: fix === undefined ? null : { start: offsets[fix], end: offsets[fix + 1] },
    });
  }

  function inspect(token, start) {
    if (token.type === 'code' && /^json(?:\s|$)/i.test(token.lang || '')) {
      checked += 1;
      const blockIndex = jsonBlocks.length;
      jsonBlocks.push(token.text);
      try {
        if (jsonResults) {
          if (!jsonResults[blockIndex].valid) throw new Error(jsonResults[blockIndex].message);
        } else {
          JSON.parse(token.text);
        }
      } catch (error) {
        const firstLineEnd = token.raw.indexOf('\n');
        const contentOffset = firstLineEnd < 0 ? -1 : token.raw.indexOf(token.text, firstLineEnd + 1);
        let fix = contentOffset < 0 ? null : trailingCommaFix(token.text);
        if (jsonResults && fix !== jsonResults[blockIndex].fix_offset) fix = null;
        addResult(start, start + token.raw.length, `JSON 语法错误：${error.message}`,
          fix === null ? undefined : start + contentOffset + fix);
      }
    } else if (!token.literal && (token.type === 'inlineKatex' || token.type === 'blockKatex' || token.type === 'extraMath' || token.type === 'blockExtraMath')) {
      checked += 1;
      try {
        katex.renderToString(token.text, {
          displayMode: token.displayMode,
          throwOnError: true,
          strict: 'error',
          trust: false,
          maxExpand: 1000,
          maxSize: 20,
        });
      } catch (error) {
        addResult(start, start + token.raw.length, `公式语法或支持范围问题：${error.message}`);
      }
    } else if (token.type === 'text' && !token.tokens) {
      for (const match of token.raw.matchAll(/^[ \t]{0,3}\$\$[ \t]*$/gm)) {
        addResult(start + match.index, start + match.index + match[0].length,
          '公式分隔符未匹配或格式不受支持，请检查上下的 $$。');
        if (results.length >= 100) break;
      }
    }
  }

  function visit(tokens, parent, parentStart) {
    let cursor = 0;
    for (const token of tokens || []) {
      if (results.length >= 100) {
        truncated = true;
        break;
      }
      if (typeof token.raw !== 'string' || !token.raw) continue;
      const index = parent.indexOf(token.raw, cursor);
      if (index < 0) {
        unlocated += 1;
        continue;
      }
      cursor = index + token.raw.length;
      const start = parentStart + index;
      inspect(token, start);
      if (token.tokens) visit(token.tokens, token.raw, start);
      if (token.items) visit(token.items, token.raw, start);
      if (token.type === 'table') visitTable(token, start);
    }
  }

  function visitTable(table, tableStart) {
    const lines = table.raw.split('\n');
    const offsets = [];
    let offset = 0;
    for (const line of lines) {
      offsets.push(offset);
      offset += line.length + 1;
    }
    const rows = [table.header, ...table.rows];
    rows.forEach((row, rowIndex) => {
      const lineIndex = rowIndex === 0 ? 0 : rowIndex + 1;
      const line = lines[lineIndex] || '';
      const cells = [];
      let cellStart = 0;
      for (let index = 0; index < line.length; index++) {
        if (line[index] !== '|') continue;
        let slashes = 0;
        for (let previous = index - 1; previous >= 0 && line[previous] === '\\'; previous--) slashes++;
        if (slashes % 2) continue;
        cells.push({ raw: line.slice(cellStart, index), start: cellStart });
        cellStart = index + 1;
      }
      cells.push({ raw: line.slice(cellStart), start: cellStart });
      if (cells.length && !cells[0].raw.trim()) cells.shift();
      if (cells.length && !cells[cells.length - 1].raw.trim()) cells.pop();

      row.forEach((cell, cellIndex) => {
        if (!cell.text) return;
        const original = cells[cellIndex];
        if (!original || original.raw.trim() !== cell.text) {
          unlocated += 1;
          return;
        }
        const leading = original.raw.length - original.raw.trimStart().length;
        visit(cell.tokens, cell.text, tableStart + offsets[lineIndex] + original.start + leading);
      });
    });
  }

  visit(marked.lexer(text), text, 0);
  return { results, checked, unlocated, truncated, jsonBlocks };
}

function validateCoreReport(report, source) {
  const nonnegativeInteger = (value) => Number.isSafeInteger(value) && value >= 0;
  const validRange = (range) => nonnegativeInteger(range?.start) && nonnegativeInteger(range?.end) &&
    range.start <= range.end && range.end <= source.length;
  if (!Array.isArray(report?.diagnostics) || report.diagnostics.length > 100 ||
      !nonnegativeInteger(report.checked_json) || !nonnegativeInteger(report.checked_math) ||
      !nonnegativeInteger(report.unlocated) || typeof report.truncated !== 'boolean') {
    throw new Error('无效的文档检查结果');
  }
  for (const diagnostic of report.diagnostics) {
    if (!validRange(diagnostic) || !Number.isSafeInteger(diagnostic.line) || diagnostic.line < 1 ||
        typeof diagnostic.rule !== 'string' || typeof diagnostic.severity !== 'string' ||
        typeof diagnostic.message !== 'string') {
      throw new Error('无效的文档检查位置');
    }
    const fix = diagnostic.fix;
    if (fix != null && (!validRange(fix) || typeof fix.expected !== 'string' ||
        typeof fix.replacement !== 'string' || source.slice(fix.start, fix.end) !== fix.expected)) {
      throw new Error('无效的文档修复建议');
    }
  }
  return report;
}

export function createDocumentChecker({ document, input, marked, katex, getDocument, checkJson, analyzeDocument }) {
  const button = document.getElementById('btnCheckDocument');
  const panel = document.getElementById('checkPanel');
  const summary = document.getElementById('checkSummary');
  const list = document.getElementById('checkResults');
  const close = document.getElementById('btnCloseCheck');
  const undo = document.getElementById('btnUndoCheck');
  if (!button || !panel || !summary || !list || !close || !undo) {
    return { setEditable() {}, invalidate() {} };
  }

  let snapshot = null;
  let undoState = null;

  function invalidate() {
    if (snapshot) {
      snapshot = null;
      summary.textContent = '文档已变化，请重新检查。';
      list.replaceChildren();
    }
    if (undoState && (undoState.after !== input.value || undoState.doc !== getDocument())) {
      undoState = null;
      undo.classList.add('hidden');
    }
  }

  function notifyInput() {
    input.dispatchEvent(new document.defaultView.Event('input', { bubbles: true }));
  }

  function validSnapshot() {
    return snapshot && snapshot.doc === getDocument() && snapshot.content === input.value;
  }

  function staleSnapshot(currentSnapshot) {
    if (snapshot !== currentSnapshot) return true;
    if (!validSnapshot()) {
      invalidate();
      return true;
    }
    return false;
  }

  function renderResult(result) {
    const item = document.createElement('li');
    const locate = document.createElement('button');
    locate.type = 'button';
    locate.className = 'button';
    locate.textContent = `第 ${result.line} 行`;
    locate.addEventListener('click', () => {
      if (!validSnapshot()) return invalidate();
      input.focus();
      input.setSelectionRange(result.start, result.end);
    });
    const message = document.createElement('span');
    message.textContent = result.message;
    item.append(locate, message);

    if (result.fix) {
      const preview = document.createElement('div');
      preview.className = 'check-diff';
      const expected = result.fix.expected ?? ',';
      const replacement = result.fix.replacement ?? '';
      const contextStart = Math.max(0, Math.min(result.start, result.fix.start) - 35);
      const contextEnd = Math.min(snapshot.content.length, Math.max(result.end, result.fix.end) + 35);
      const before = snapshot.content.slice(contextStart, contextEnd);
      const fixStart = result.fix.start - contextStart;
      const fixEnd = result.fix.end - contextStart;
      for (const [label, text] of [
        ['修改前', before],
        ['修改后', before.slice(0, fixStart) + replacement + before.slice(fixEnd)],
      ]) {
        const side = document.createElement('div');
        const heading = document.createElement('strong');
        const snippet = document.createElement('pre');
        heading.textContent = label;
        snippet.textContent = text;
        side.append(heading, snippet);
        preview.appendChild(side);
      }
      const apply = document.createElement('button');
      apply.type = 'button';
      apply.className = 'button';
      apply.textContent = expected === ',' && replacement === '' ? '删除末尾逗号' : '应用修改';
      apply.addEventListener('click', () => {
        if (!validSnapshot()) return invalidate();
        if (input.value.slice(result.fix.start, result.fix.end) !== expected) return invalidate();
        const doc = getDocument();
        const beforeContent = input.value;
        input.setRangeText(replacement, result.fix.start, result.fix.end, 'end');
        const after = input.value;
        notifyInput();
        undoState = { doc, before: beforeContent, after };
        undo.classList.remove('hidden');
        summary.textContent = '已应用修改，请重新检查。';
      });
      item.append(preview, apply);
    }
    return item;
  }

  button.addEventListener('click', async () => {
    panel.classList.remove('hidden');
    list.replaceChildren();
    if (!marked || !katex || !document.defaultView.markedKatex) {
      summary.textContent = '检查组件加载失败，请刷新页面后重试。';
      return;
    }
    try {
      snapshot = { doc: getDocument(), content: input.value };
      const currentSnapshot = snapshot;
      let report = checkDocument(snapshot.content, marked, katex);
      let source = '本地检查';
      let coreReport = null;
      if (analyzeDocument) {
        summary.textContent = '正在检查 JSON 代码块和公式…';
        try {
          const result = await analyzeDocument(currentSnapshot.content);
          if (staleSnapshot(currentSnapshot)) return;
          coreReport = validateCoreReport(result, currentSnapshot.content);
          const coreJson = coreReport.diagnostics.filter((item) => item.rule.startsWith('json.'));
          const localOnly = report.results.filter((item) => {
            if (!item.message.startsWith('JSON 语法错误：')) return true;
            return coreReport.unlocated > 0 && !coreJson.some((diagnostic) =>
              item.start <= diagnostic.start && diagnostic.start <= item.end);
          });
          const results = [...coreReport.diagnostics, ...localOnly].sort((a, b) => a.start - b.start);
          report = {
            ...report,
            results: results.slice(0, 100),
            unlocated: Math.max(report.unlocated, coreReport.unlocated),
            truncated: report.truncated || coreReport.truncated || results.length > 100,
          };
          source = result.engine === 'server' ? 'Rust 服务器检查，公式排版使用本地检查' : 'Rust 本地检查，公式排版使用本地检查';
        } catch {
          if (staleSnapshot(currentSnapshot)) return;
          source = 'Rust 检查不可用，已使用本地检查';
        }
      }
      if (!coreReport && checkJson && report.jsonBlocks.length && !report.truncated) {
        summary.textContent = '正在检查 JSON 代码块和公式…';
        try {
          const response = await checkJson(report.jsonBlocks);
          if (!Array.isArray(response?.results) || response.results.length !== report.jsonBlocks.length ||
              response.results.some((result) => typeof result?.valid !== 'boolean' ||
                (!result.valid && typeof result.message !== 'string'))) {
            throw new Error('无效的检查结果');
          }
          if (staleSnapshot(currentSnapshot)) return;
          report = checkDocument(currentSnapshot.content, marked, katex, response.results);
          source = 'JSON 使用服务器检查，公式使用本地检查';
        } catch {
          if (staleSnapshot(currentSnapshot)) return;
          source = '服务器检查不可用，已使用本地检查';
        }
      }
      const checked = coreReport
        ? `Rust 已检查 ${coreReport.checked_json} 处 JSON 和 ${coreReport.checked_math} 处公式结构`
        : `已检查 ${report.checked} 处 JSON 和公式`;
      summary.textContent = `${checked}，发现 ${report.results.length} 处问题。` +
        (report.unlocated ? ' 部分嵌套内容无法定位，请人工核对。' : '') +
        (report.truncated ? ' 结果已达 100 条，请处理后重新检查。' : '') + ` ${source}。`;
      report.results.forEach((result) => list.appendChild(renderResult(result)));
    } catch {
      snapshot = null;
      summary.textContent = '检查未完成，请重试。';
    }
  });
  close.addEventListener('click', () => panel.classList.add('hidden'));
  undo.addEventListener('click', () => {
    if (!undoState || undoState.doc !== getDocument() || undoState.after !== input.value) return invalidate();
    input.setRangeText(undoState.before, 0, input.value.length, 'end');
    undoState = null;
    undo.classList.add('hidden');
    notifyInput();
    summary.textContent = '已撤销检查修改，请重新检查。';
  });

  return {
    setEditable(editable) {
      button.disabled = !editable;
      snapshot = null;
      undoState = null;
      panel.classList.add('hidden');
      undo.classList.add('hidden');
    },
    invalidate,
  };
}
