// editor.js —— 可复用的编辑器界面模块（M5 W3 集成候选，契约冻结）
// 约定：
// - 不导入演示数据，不自动绑定不存在的 DOM；
// - 不维护 token、同步状态机、API 或 localStorage（由 M1 同步控制器接管）；
// - 预览唯一插入路径：marked.parse → DOMPurify.sanitize → innerHTML；
//   在真实渲染库注入前，本模块只使用 textContent 显示正文，禁止以
//   identity 净化器把用户内容直接写入 innerHTML。

// 仅在预览时保护由空格和连线组成的文本树，保留编辑器中的原始内容。
export function prepareMarkdownForPreview(source) {
  const lines = source.split(/\r\n|\n|\r/);
  const output = [];
  let fence = null;
  let htmlBlock = null;
  let changed = false;

  function diagramLine(line, allowRoot = false) {
    const trimmed = line.trim();
    if (/^[\/\\|│├└┌┐┘┤┬┴┼─+\-\s]+$/u.test(trimmed) && /[\/\\│├└┌┐┘┤┬┴┼─]/u.test(trimmed)) {
      return 'branch';
    }
    if (/^[ \t]*[│| ]*[├└┌┐][─-]+[ \t]*[^\s].*$/u.test(line)) {
      return 'branch-node';
    }
    if (!/^[ \t]*[\p{L}\p{N}_][\p{L}\p{N}_ .,:=+\-()[\]]*$/u.test(line)) return null;
    if (/^[ \t]{2,}/.test(line) || /^\d/.test(line) || (allowRoot && /^[A-Za-z_][\w.-]*$/.test(line))) {
      return 'node';
    }
    return null;
  }

  for (let index = 0; index < lines.length;) {
    const line = lines[index];
    const marker = line.match(/^[ \t]*(`{3,}|~{3,})/);
    if (fence) {
      output.push(line);
      if (marker && marker[1][0] === fence[0] && marker[1].length >= fence.length && line.trim() === marker[1]) fence = null;
      index++;
      continue;
    }
    if (htmlBlock) {
      output.push(line);
      if (new RegExp(`</${htmlBlock}\\s*>`, 'i').test(line)) htmlBlock = null;
      index++;
      continue;
    }
    if (marker) {
      fence = marker[1];
      output.push(line);
      index++;
      continue;
    }
    const htmlOpening = line.match(/^[ \t]*<(pre|script|style)(?:\s|>)/i);
    if (htmlOpening) {
      if (!new RegExp(`</${htmlOpening[1]}\\s*>`, 'i').test(line)) htmlBlock = htmlOpening[1];
      output.push(line);
      index++;
      continue;
    }
    if (!diagramLine(line, true)) {
      output.push(line);
      index++;
      continue;
    }

    let end = index;
    let lastContent = index;
    let nodes = 0;
    let branches = 0;
    while (end < lines.length) {
      const kind = diagramLine(lines[end], end === index);
      if (!kind && lines[end].trim()) break;
      if (kind) {
        if (kind.includes('node')) nodes++;
        if (kind.includes('branch')) branches++;
        lastContent = end + 1;
      }
      end++;
    }
    if (nodes >= 2 && branches >= 1) {
      const heading = output[output.length - 1];
      if (heading && /^[^\s#*+`>].{0,40}(?:树|结构|结果|示意图|图示|目录)[：:]?$/u.test(heading)
          && output.length > 1 && output[output.length - 2].trim()) {
        output.splice(output.length - 1, 0, '');
      }
      output.push('', '```text');
      for (let row = index; row < lastContent; row++) output.push(lines[row]);
      output.push('```', '');
      changed = true;
    } else {
      for (let row = index; row < lastContent; row++) output.push(lines[row]);
    }
    index = lastContent;
  }
  return changed ? output.join('\n') : source;
}

export function createEditor({
  titleInput,
  contentInput,
  previewElement,
  parseMarkdown,
  sanitizeHtml,
}) {
  if (!titleInput || !contentInput || !previewElement) {
    throw new TypeError(
      "createEditor: titleInput、contentInput、previewElement 均为必填参数"
    );
  }

  const mdParser = typeof parseMarkdown === "function" ? parseMarkdown : null;
  const htmlSanitizer = typeof sanitizeHtml === "function" ? sanitizeHtml : null;

  let inputHandlers = [];
  let destroyed = false;
  let previewRevision = 0;

  function renderPreview() {
    const content = contentInput.value;
    const revision = ++previewRevision;
    if (mdParser && htmlSanitizer) {
      const apply = (html) => {
        if (!destroyed && revision === previewRevision && content === contentInput.value) {
          previewElement.innerHTML = htmlSanitizer(html);
        }
      };
      try {
        const result = mdParser(content);
        if (result && typeof result.then === 'function') {
          result.then(apply).catch(() => {
            if (!destroyed && revision === previewRevision) previewElement.textContent = content;
          });
        } else {
          apply(result);
        }
      } catch {
        previewElement.textContent = content;
      }
    } else {
      // 阶段1：渲染库接入前，预览区显示正文原文，不把用户内容当 HTML 执行
      previewElement.textContent = content;
    }
  }

  function notify() {
    if (destroyed) return;
    const payload = { title: titleInput.value, content: contentInput.value };
    inputHandlers.slice().forEach((cb) => {
      try {
        cb(payload);
      } catch (err) {
        console.error("editor onInput callback error:", err);
      }
    });
  }

  function handleTitleInput() {
    notify();
  }

  function handleContentInput() {
    renderPreview();
    notify();
  }

  titleInput.addEventListener("input", handleTitleInput);
  contentInput.addEventListener("input", handleContentInput);

  return {
    getValue() {
      return { title: titleInput.value, content: contentInput.value };
    },

    // 加载文档：更新输入与预览，但不触发 onInput（加载不算用户编辑）。
    setValue({ title, content } = {}) {
      titleInput.value = title ?? "";
      contentInput.value = content ?? "";
      renderPreview();
    },

    // 别名方法，兼容 setValues 调用
    setValues(values) {
      this.setValue(values);
    },

    // 订阅输入事件：标题或正文 input 后回调一次，载荷为完整 {title, content}。
    // 返回 unsubscribe 函数。
    onInput(callback) {
      if (typeof callback !== "function") {
        throw new TypeError("onInput: 需要函数参数");
      }
      inputHandlers.push(callback);
      let subscribed = true;
      return function unsubscribe() {
        if (!subscribed) return;
        subscribed = false;
        inputHandlers = inputHandlers.filter((cb) => cb !== callback);
      };
    },

    // 移除本实例全部事件监听与订阅，避免重复初始化多次触发。
    destroy() {
      if (destroyed) return;
      destroyed = true;
      previewRevision += 1;
      titleInput.removeEventListener("input", handleTitleInput);
      contentInput.removeEventListener("input", handleContentInput);
      inputHandlers = [];
    },
  };
}

// 工具栏插入与手动输入走相同的输入事件，保留选区和自动保存。
export function insertMathTemplate(input, template) {
  if (input.readOnly) return false;
  const start = input.selectionStart;
  const end = input.selectionEnd;
  const selected = input.value.slice(start, end);
  let prefix;
  let suffix;
  let caret;

  if (template === 'inline') {
    prefix = '$';
    suffix = '$';
  } else if (template === 'fraction') {
    prefix = '$\\frac{';
    suffix = '}{}$';
  } else if (template === 'root') {
    prefix = '$\\sqrt{';
    suffix = '}$';
  } else if (template === 'display') {
    const before = input.value.slice(0, start);
    const after = input.value.slice(end);
    const beforeBreak = !before || before.endsWith('\n\n') ? '' : before.endsWith('\n') ? '\n' : '\n\n';
    const afterBreak = !after || after.startsWith('\n\n') ? '' : after.startsWith('\n') ? '\n' : '\n\n';
    prefix = beforeBreak + '$$\n';
    suffix = '\n$$' + afterBreak;
  } else {
    return false;
  }

  const replacement = prefix + selected + suffix;
  caret = start + prefix.length + selected.length;
  if (template === 'fraction' && selected) caret += 2;
  const expected = input.value.slice(0, start) + replacement + input.value.slice(end);
  input.focus();
  input.setSelectionRange(start, end);
  let inserted = false;
  if (typeof input.ownerDocument.execCommand === 'function') {
    try {
      inserted = input.ownerDocument.execCommand('insertText', false, replacement) && input.value === expected;
    } catch {
      inserted = false;
    }
  }
  if (!inserted) {
    input.setRangeText(replacement, start, end, 'end');
    input.dispatchEvent(new input.ownerDocument.defaultView.Event('input', { bubbles: true }));
  }
  input.setSelectionRange(caret, caret);
  return true;
}

// 在 Markdown 分词时识别常见的无分隔符 LaTeX 命令，代码块仍由 Marked 处理。
const COMMAND = /^\\(text|mathrm|mathbf|mathit|operatorname|frac|dfrac|tfrac|sqrt|vert|lvert|rvert|Vert|alpha|beta|gamma|delta|Delta|theta|lambda|mu|pi|sigma|infty|times|cdot|leq|geq|neq|approx|pm|mp|rightarrow|leftarrow|notin|nabla|partial|sum|prod|int|le|ge|ne|in)(?![A-Za-z])/;
const NEEDS_GROUP = new Map([
  ['text', 1], ['mathrm', 1], ['mathbf', 1], ['mathit', 1],
  ['operatorname', 1], ['frac', 2], ['dfrac', 2], ['tfrac', 2], ['sqrt', 1],
]);

function readGroup(source, start) {
  if (source[start] !== '{') return null;
  let depth = 0;
  for (let index = start; index < source.length && index - start < 2048 && source[index] !== '\n'; index += 1) {
    if (source[index] === '\\') {
      index += 1;
    } else if (source[index] === '{') {
      depth += 1;
    } else if (source[index] === '}' && --depth === 0) {
      return index + 1;
    }
  }
  return null;
}

function bareCommand(source) {
  const match = source.match(COMMAND);
  if (!match) return null;
  const command = match[1];
  let end = match[0].length;
  const groups = NEEDS_GROUP.get(command) || 0;
  if (command === 'sqrt' && source[end] === '[') {
    const close = source.indexOf(']', end + 1);
    if (close < 0 || source.slice(end, close).includes('\n')) return null;
    end = close + 1;
  }
  for (let index = 0; index < groups; index += 1) {
    while (source[end] === ' ' || source[end] === '\t') end += 1;
    end = readGroup(source, end);
    if (end === null) return null;
  }
  // 识别截图中常见的 \vert{}，避免把空花括号留在预览里。
  if (groups === 0 && source.slice(end, end + 2) === '{}') end += 2;
  return source.slice(0, end);
}

function delimited(source, open, close, displayMode) {
  if (!source.startsWith(open)) return null;
  const candidate = source.slice(0, 16384);
  let end = candidate.indexOf(close, open.length);
  while (end >= 0) {
    let slashes = 0;
    for (let index = end - 1; index >= 0 && source[index] === '\\'; index -= 1) slashes += 1;
    if (slashes % 2 === 0) {
      const raw = source.slice(0, end + close.length);
      return { type: 'delimiterKatex', raw, text: source.slice(open.length, end).trim(), displayMode };
    }
    end = candidate.indexOf(close, end + close.length);
  }
  return null;
}

export function createMathExtension(katex) {
  const renderMath = (token) => katex.renderToString(token.text, {
    displayMode: token.displayMode,
    throwOnError: false,
    trust: false,
    maxExpand: 1000,
    maxSize: 20,
  });
  return {
    extensions: [{
      name: 'blockExtraMath',
      level: 'block',
      tokenizer(source) {
        const bracket = source.match(/^ {0,3}\\\[[ \t]*\n/);
        if (bracket) {
          const close = /^ {0,3}\\\][ \t]*(?:\n|$)/gm;
          close.lastIndex = bracket[0].length;
          const match = close.exec(source);
          if (match) {
            const end = match.index + match[0].length;
            return { type: 'blockExtraMath', raw: source.slice(0, end), text: source.slice(bracket[0].length, match.index).trim(), displayMode: true };
          }
        }
        const environment = source.match(/^ {0,3}\\begin\{(equation\*?|align\*?|aligned|gather\*?|gathered|cases|matrix|pmatrix|bmatrix)\}/);
        if (environment) {
          const ending = `\\end{${environment[1]}}`;
          const end = source.indexOf(ending, environment[0].length);
          if (end >= 0) {
            const raw = source.slice(0, end + ending.length);
            return { type: 'blockExtraMath', raw, text: raw.trim(), displayMode: true };
          }
        }
      },
      renderer: renderMath,
    }, {
      name: 'extraMath',
      level: 'inline',
      start(source) {
        for (let index = source.indexOf('\\'); index >= 0; index = source.indexOf('\\', index + 1)) {
          const rest = source.slice(index);
          if (rest.startsWith('\\(') || rest.startsWith('\\[') || COMMAND.test(rest)) return index;
        }
      },
      tokenizer(source) {
        const wrapped = delimited(source, '\\(', '\\)', false) || delimited(source, '\\[', '\\]', true);
        if (wrapped) return { ...wrapped, type: 'extraMath' };
        const raw = bareCommand(source);
        if (raw) return { type: 'extraMath', raw, text: raw, displayMode: false };
        const incomplete = source.match(COMMAND);
        if (incomplete) return { type: 'extraMath', raw: incomplete[0], text: incomplete[0], literal: true };
      },
      renderer(token) {
        return token.literal ? token.raw : renderMath(token);
      },
    }],
  };
}
