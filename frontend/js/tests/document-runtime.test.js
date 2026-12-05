import { test } from 'node:test';
import assert from 'node:assert/strict';
import { JSDOM } from 'jsdom';
import createDOMPurify from 'dompurify';
import katex from 'katex';
import { createEditor } from '../editor.js';
import { createDocumentRuntime, renderMathFragments } from '../document-runtime.js';

test('asynchronous preview discards results for earlier input', async () => {
  const dom = new JSDOM('<input id="title"><textarea></textarea><div id="preview"></div>');
  const document = dom.window.document;
  const input = document.querySelector('textarea');
  const preview = document.getElementById('preview');
  const pending = [];
  const editor = createEditor({
    titleInput: document.getElementById('title'), contentInput: input, previewElement: preview,
    parseMarkdown: (value) => new Promise((resolve) => pending.push({ value, resolve })),
    sanitizeHtml: (html) => createDOMPurify(dom.window).sanitize(html),
  });
  editor.setValue({ content: 'old' });
  editor.setValue({ content: 'new' });
  pending[1].resolve('<p>new</p>');
  await Promise.resolve();
  pending[0].resolve('<p>old</p>');
  await Promise.resolve();
  assert.equal(preview.textContent, 'new');
  editor.destroy();
});

test('math output and untrusted HTML pass through the sanitizer', () => {
  const dom = new JSDOM('');
  const html = renderMathFragments({
    html: '<p><!--unique-0--><img src=x onerror="alert(1)"><script>alert(2)</script></p>',
    marker_prefix: 'unique-', math: [{ text: 'x^2', display_mode: false }],
  }, dom.window.document, katex);
  const clean = createDOMPurify(dom.window).sanitize(html);
  assert.match(clean, /class="katex"/);
  assert.doesNotMatch(clean, /onerror|<script/i);
});

test('worker failures reject pending and future requests', async () => {
  class BrokenWorker {
    constructor() { this.handlers = {}; }
    addEventListener(name, handler) { this.handlers[name] = handler; }
    postMessage() { this.handlers.error(); }
    terminate() {}
  }
  const runtime = createDocumentRuntime({ WorkerClass: BrokenWorker });
  await assert.rejects(runtime.render('hello'), /线程加载失败/);
  await assert.rejects(runtime.analyze('hello'), /线程加载失败/);
});

test('worker-rendered display math uses spans and is sanitized without rerendering', () => {
  const dom = new JSDOM('');
  const html = renderMathFragments({
    html: '<ul><li><span><!--unique-0--></span></li></ul>',
    marker_prefix: 'unique-',
    math: [{ text: 'x', display_mode: true }],
    math_html: ['<span class="katex-display">x</span><img src=x onerror="alert(1)">'],
  }, dom.window.document, { renderToString() { throw new Error('must use worker result'); } });
  const clean = createDOMPurify(dom.window).sanitize(html);
  const template = dom.window.document.createElement('template');
  template.innerHTML = clean;
  assert.ok(template.content.querySelector('li span .katex-display'));
  assert.equal(template.content.querySelector('li div'), null);
  assert.doesNotMatch(clean, /onerror/);
});
