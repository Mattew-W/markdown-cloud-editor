import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { JSDOM } from 'jsdom';
import { checkDocument, createDocumentChecker } from '../document-check.js';
import { createMathExtension, insertMathTemplate } from '../editor.js';

function setup() {
  const html = readFileSync(new URL('../../index.html', import.meta.url), 'utf8');
  const dom = new JSDOM(html, { url: 'http://localhost/', runScripts: 'outside-only' });
  const { window } = dom;
  for (const file of ['marked/marked.min.js', 'dompurify/purify.min.js', 'katex/katex.min.js', 'marked-katex-extension/index.umd.js']) {
    window.eval(readFileSync(new URL(`../../vendor/${file}`, import.meta.url), 'utf8'));
  }
  window.marked.use(window.markedKatex({ nonStandard: true, throwOnError: false, trust: false, maxExpand: 1000, maxSize: 20 }));
  window.marked.use(createMathExtension(window.katex));
  return dom;
}

test('正文中的常见 LaTeX 命令和括号公式会渲染，代码和转义内容保留', () => {
  const dom = setup();
  const { window } = dom;
  const source = [
    String.raw`设节点的平衡因子为 \text{BF} = h(\text{左子树}) - h(\text{右子树})，当 \vert{}\text{BF}\vert{} > 1。`,
    '',
    String.raw`* 插入 2（\text{BF} = 0）。`,
    '',
    String.raw`\(\frac{1}{2}\) 和 \[x^2\]，还有 $x+1$。`,
    '',
    '`\\text{BF}` 和 \\\\text{BF}',
    '',
    '```text',
    String.raw`\text{BF}`,
    '```',
  ].join('\n');
  const preview = window.document.createElement('div');
  preview.innerHTML = window.DOMPurify.sanitize(window.marked.parse(source));
  assert.equal(preview.querySelectorAll('.katex').length, 10);
  const visible = preview.querySelector('p').cloneNode(true);
  visible.querySelectorAll('.katex-mathml').forEach((element) => element.remove());
  assert.match(visible.textContent, /左子树/);
  assert.doesNotMatch(visible.textContent, /\\text|\\vert/);
  assert.equal(preview.querySelector('p code').textContent, String.raw`\text{BF}`);
  assert.equal(preview.querySelector('pre code').textContent.trim(), String.raw`\text{BF}`);
  assert.match(preview.textContent, /\\text\{BF\}/);
  dom.window.close();
});

test('正文公式语法错误也进入检查结果并指向原文', () => {
  const dom = setup();
  const source = String.raw`内容 \(\badcommand\) 和 \frac{1}{2}`;
  const report = checkDocument(source, dom.window.marked, dom.window.katex);
  assert.equal(report.checked, 2);
  assert.equal(report.results.length, 1);
  assert.equal(source.slice(report.results[0].start, report.results[0].end), String.raw`\(\badcommand\)`);
  dom.window.close();
});

test('尚未写完的命令按原文显示，继续输入后可以正确渲染', () => {
  const dom = setup();
  const { window } = dom;
  const incomplete = String.raw`正在输入 \text{`;
  const complete = String.raw`正在输入 \text{BF}`;
  const preview = window.document.createElement('div');
  preview.innerHTML = window.DOMPurify.sanitize(window.marked.parse(incomplete));
  assert.match(preview.textContent.trimEnd(), /\\text\{$/);
  assert.equal(checkDocument(incomplete, window.marked, window.katex).checked, 0);
  preview.innerHTML = window.DOMPurify.sanitize(window.marked.parse(complete));
  assert.ok(preview.querySelector('.katex'));
  dom.window.close();
});

test('多行括号和对齐环境按独立公式显示并进入检查', () => {
  const dom = setup();
  const { window } = dom;
  const source = [
    String.raw`\[`,
    String.raw`\frac{1}{2}`,
    '',
    '+ x',
    String.raw`\]`,
    '',
    String.raw`\begin{align}`,
    String.raw`a &= b + c \\`,
    String.raw`d &= e`,
    String.raw`\end{align}`,
  ].join('\n');
  const preview = window.document.createElement('div');
  preview.innerHTML = window.DOMPurify.sanitize(window.marked.parse(source));
  assert.equal(preview.querySelectorAll('.katex-display').length, 2);
  assert.equal(checkDocument(source, window.marked, window.katex).checked, 2);
  dom.window.close();
});

test('公式工具保留选区并通知自动保存，非编辑状态不能插入', () => {
  const dom = setup();
  const input = dom.window.document.getElementById('docContent');
  input.readOnly = false;
  input.value = '前 x 后';
  input.setSelectionRange(2, 3);
  let edits = 0;
  input.addEventListener('input', () => { edits += 1; });
  assert.equal(insertMathTemplate(input, 'fraction'), true);
  assert.equal(input.value, String.raw`前 $\frac{x}{}$ 后`);
  assert.equal(input.selectionStart, input.value.indexOf('}{}') + 2);
  assert.equal(edits, 1);
  input.readOnly = true;
  assert.equal(insertMathTemplate(input, 'root'), false);
  assert.equal(edits, 1);
  dom.window.close();
});

test('独立公式工具在段落间插入可渲染和检查的公式块', () => {
  const dom = setup();
  const { window } = dom;
  const input = window.document.getElementById('docContent');
  input.readOnly = false;
  for (const [before, after] of [['前文', '后文'], ['前文\n', '\n后文'], ['前文\n\n', '\n\n后文'], ['', '']]) {
    input.value = `${before}x^2${after}`;
    input.setSelectionRange(before.length, before.length + 3);
    assert.equal(insertMathTemplate(input, 'display'), true);
    const preview = window.document.createElement('div');
    preview.innerHTML = window.DOMPurify.sanitize(window.marked.parse(input.value));
    assert.equal(preview.querySelectorAll('.katex-display').length, 1);
    const report = checkDocument(input.value, window.marked, window.katex);
    assert.equal(report.checked, 1);
    assert.equal(report.results.length, 0);
  }
  dom.window.close();
});

test('表格中的公式逐格检查并定位，无法准确映射的单元格会报告', () => {
  const dom = setup();
  const source = '| $\\badcommand$ | 合法 |\r\n| --- | --- |\r\n| $\\badcommand$ | $x$ |\r\n| 带\\|竖线 $x$ | $\\badcommand$ |';
  const report = checkDocument(source, dom.window.marked, dom.window.katex);
  assert.equal(report.checked, 4);
  assert.equal(report.results.length, 3);
  assert.deepEqual(report.results.map((result) => result.line), [1, 3, 4]);
  for (const result of report.results) {
    assert.equal(source.slice(result.start, result.end), '$\\badcommand$');
  }
  assert.equal(report.unlocated, 1);
  dom.window.close();
});

test('检查 JSON 和公式并保留原文位置，代码里的公式不被检查', () => {
  const dom = setup();
  const source = '中文\r\n\r\n```json\r\n{"x": 1,}\r\n```\r\n\r\n```text\r\n$\\bad$\r\n```\r\n\r\n$\\badcommand$';
  const report = checkDocument(source, dom.window.marked, dom.window.katex);
  assert.equal(report.checked, 2);
  assert.equal(report.results.length, 2);
  assert.equal(report.results[0].line, 3);
  assert.equal(source.slice(report.results[0].fix.start, report.results[0].fix.end), ',');
  assert.equal(source.slice(report.results[1].start, report.results[1].end), '$\\badcommand$');
  dom.window.close();
});

test('检查修改必须匹配原文，应用和撤销都触发输入事件', () => {
  const dom = setup();
  const { document } = dom.window;
  const input = document.getElementById('docContent');
  const doc = { id: 'one' };
  const checker = createDocumentChecker({ document, input, marked: dom.window.marked, katex: dom.window.katex, getDocument: () => doc });
  checker.setEditable(true);
  input.value = '```json\n{"a":1,}\n```';
  let inputEvents = 0;
  input.addEventListener('input', () => { inputEvents += 1; checker.invalidate(); });
  document.getElementById('btnCheckDocument').click();
  document.querySelector('#checkResults li button:last-child').click();
  assert.equal(input.value, '```json\n{"a":1}\n```');
  assert.equal(inputEvents, 1);
  document.getElementById('btnUndoCheck').click();
  assert.equal(input.value, '```json\n{"a":1,}\n```');
  assert.equal(inputEvents, 2);

  document.getElementById('btnCheckDocument').click();
  const oldButton = document.querySelector('#checkResults li button:last-child');
  input.value += '\n变化';
  oldButton.click();
  assert.match(input.value, /1,}/);
  assert.match(document.getElementById('checkSummary').textContent, /重新检查/);
  dom.window.close();
});

test('实际 vendor 公式预览经 DOMPurify 后保留公式并清除危险内容', () => {
  const dom = setup();
  const { window } = dom;
  const html = window.marked.parse('公式 $x^2$\n\n<img src=x onerror="alert(1)">\n\n$\\href{javascript:alert(1)}{x}$\n\n\\(\\href{javascript:alert(1)}{x}\\)');
  const output = window.document.createElement('div');
  output.innerHTML = window.DOMPurify.sanitize(html);
  assert.ok(output.querySelector('.katex'));
  assert.ok(output.querySelector('math'));
  assert.equal(output.querySelector('[onerror]'), null);
  assert.equal(output.querySelector('[href^="javascript:"]'), null);
  dom.window.close();
});

test('服务器不可用时本地检查，迟到的结果不会作用于已修改的文档', async () => {
  const dom = setup();
  const { document } = dom.window;
  const input = document.getElementById('docContent');
  const doc = { id: 'one' };
  let settle;
  const checker = createDocumentChecker({
    document, input, marked: dom.window.marked, katex: dom.window.katex, getDocument: () => doc,
    checkJson: () => new Promise((resolve, reject) => { settle = { resolve, reject }; }),
  });
  checker.setEditable(true);
  input.addEventListener('input', () => checker.invalidate());
  input.value = '```json\n{"a":1,}\n```';
  document.getElementById('btnCheckDocument').click();
  settle.reject(new Error('offline'));
  await new Promise((resolve) => setImmediate(resolve));
  assert.match(document.getElementById('checkSummary').textContent, /本地检查/);
  assert.equal(document.querySelectorAll('#checkResults li').length, 1);

  document.getElementById('btnCheckDocument').click();
  input.value += '\n新内容';
  input.dispatchEvent(new dom.window.Event('input'));
  settle.resolve({ results: [{ valid: true, message: null }] });
  await new Promise((resolve) => setImmediate(resolve));
  assert.match(document.getElementById('checkSummary').textContent, /重新检查/);
  assert.equal(document.querySelectorAll('#checkResults li').length, 0);
  dom.window.close();
});

test('Rust 诊断使用原文 UTF-16 位置，修复预览、应用和撤销保留内容', async () => {
  const dom = setup();
  const { document } = dom.window;
  const input = document.getElementById('docContent');
  const doc = { id: 'one' };
  const source = '前😀\r\n```json\r\n{"😀":1,}\r\n```';
  input.value = source;
  const originalValue = input.value;
  const comma = originalValue.indexOf(',}');
  const checker = createDocumentChecker({
    document, input, marked: dom.window.marked, katex: dom.window.katex, getDocument: () => doc,
    analyzeDocument: async () => ({
      checked_json: 1, checked_math: 0, unlocated: 0, truncated: false,
      diagnostics: [{
        rule: 'json.syntax', severity: 'error', message: 'JSON 语法错误',
        start: comma + 1, end: comma + 2, line: 3,
        fix: { start: comma, end: comma + 1, expected: ',', replacement: '' },
      }],
    }),
  });
  checker.setEditable(true);
  input.addEventListener('input', () => checker.invalidate());
  document.getElementById('btnCheckDocument').click();
  await new Promise((resolve) => setImmediate(resolve));
  assert.match(document.getElementById('checkSummary').textContent, /Rust 本地检查/);
  assert.equal(document.querySelectorAll('#checkResults li').length, 1);
  const previews = document.querySelectorAll('#checkResults pre');
  assert.match(previews[0].textContent, /1,}/);
  assert.match(previews[1].textContent, /1}/);
  document.querySelector('#checkResults li button:last-child').click();
  assert.equal(input.value, originalValue.replace(',}', '}'));
  document.getElementById('btnUndoCheck').click();
  assert.equal(input.value, originalValue);
  dom.window.close();
});

test('Rust 返回迟到或修复位置不可信时保护当前文档', async () => {
  const dom = setup();
  const { document } = dom.window;
  const input = document.getElementById('docContent');
  let currentDoc = { id: 'one' };
  let settle;
  const checker = createDocumentChecker({
    document, input, marked: dom.window.marked, katex: dom.window.katex, getDocument: () => currentDoc,
    analyzeDocument: () => new Promise((resolve) => { settle = resolve; }),
  });
  checker.setEditable(true);
  input.value = '```json\n{"a":1,}\n```';
  document.getElementById('btnCheckDocument').click();
  currentDoc = { id: 'two' };
  settle({ checked_json: 0, checked_math: 0, unlocated: 0, truncated: false, diagnostics: [] });
  await new Promise((resolve) => setImmediate(resolve));
  assert.match(document.getElementById('checkSummary').textContent, /重新检查/);
  assert.equal(document.querySelectorAll('#checkResults li').length, 0);

  document.getElementById('btnCheckDocument').click();
  settle({
    checked_json: 1, checked_math: 0, unlocated: 0, truncated: false,
    diagnostics: [{
      rule: 'json.syntax', severity: 'error', message: 'bad', start: 0, end: 1, line: 1,
      fix: { start: 0, end: 1, expected: 'X', replacement: '' },
    }],
  });
  await new Promise((resolve) => setImmediate(resolve));
  assert.match(document.getElementById('checkSummary').textContent, /Rust 检查不可用/);
  assert.equal(input.value, '```json\n{"a":1,}\n```');
  assert.equal(document.querySelectorAll('#checkResults li').length, 1);
  dom.window.close();
});

test('Rust 检查保留 KaTeX 支持范围和未配对独立分隔符的本地提示', async () => {
  const dom = setup();
  const { document } = dom.window;
  const input = document.getElementById('docContent');
  const checker = createDocumentChecker({
    document, input, marked: dom.window.marked, katex: dom.window.katex, getDocument: () => 'doc',
    analyzeDocument: async () => ({ checked_json: 0, checked_math: 1, unlocated: 0, truncated: false, diagnostics: [] }),
  });
  checker.setEditable(true);
  input.value = '$\\badcommand$\n\n$$';
  document.getElementById('btnCheckDocument').click();
  await new Promise((resolve) => setImmediate(resolve));
  assert.match(document.getElementById('checkResults').textContent, /公式语法或支持范围问题/);
  assert.match(document.getElementById('checkResults').textContent, /公式分隔符未匹配/);
  dom.window.close();
});

test('文档界面的检查修改进入现有保存流程', async () => {
  const dom = setup();
  const { window } = dom;
  Object.assign(globalThis, {
    window, document: window.document, sessionStorage: window.sessionStorage,
    localStorage: window.localStorage, confirm: () => true,
  });
  sessionStorage.setItem('mce_token', 'test-token');
  sessionStorage.setItem('mce_user', JSON.stringify({ id: 'user', username: 'writer' }));
  const doc = { id: 'doc', title: '文档', content: '```json\n{"a":1,}\n```', version: 1, updated_at: '2026-01-01' };
  const writes = [];
  globalThis.fetch = async (url, options = {}) => {
    if (String(url).endsWith('/checks/json')) {
      return new Response(JSON.stringify({ results: [{ valid: false, message: '尾随逗号', fix_offset: 6 }] }));
    }
    if (options.method === 'PUT') {
      const body = JSON.parse(options.body);
      writes.push(body);
      Object.assign(doc, { content: body.content, title: body.title, version: doc.version + 1 });
      return new Response(JSON.stringify({ id: doc.id, version: doc.version, updated_at: doc.updated_at }));
    }
    const body = String(url).includes('?limit=') ? { documents: [doc], total: 1 } : doc;
    return new Response(JSON.stringify(body));
  };
  const tick = () => new Promise((resolve) => setImmediate(resolve));
  await import('../app.js?document-check-integration');
  await tick(); await tick();
  document.getElementById('btnCheckDocument').click();
  await tick(); await tick();
  assert.match(document.getElementById('checkSummary').textContent, /服务器检查/);
  document.querySelector('#checkResults li button:last-child').click();
  document.getElementById('btnSaveNow').click();
  await tick(); await tick();
  assert.equal(writes.length, 1);
  assert.equal(writes[0].content, '```json\n{"a":1}\n```');
  assert.equal(writes[0].expected_version, 1);
  document.getElementById('btnAuthToggle').click();
  dom.window.close();
});
