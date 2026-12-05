import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { initSync, analyze_document, check_json_blocks, render_markdown } from '../../vendor/document-wasm/document_wasm.js';

initSync({ module: readFileSync(new URL('../../vendor/document-wasm/document_wasm_bg.wasm', import.meta.url)) });

test('bundled Rust WASM checks JSON and reports UTF-16 fixes', () => {
  const source = '中文😀\r\n```json\r\n{"n":1,}\r\n```';
  const report = JSON.parse(analyze_document(source));
  const issue = report.diagnostics.find((item) => item.rule === 'json.syntax');
  assert.equal(report.checked_json, 1);
  assert.ok(issue);
  assert.equal(source.slice(issue.fix.start, issue.fix.end), ',');
  assert.equal(issue.fix.replacement, '');
  const results = JSON.parse(check_json_blocks(JSON.stringify(['{"n":1}', '{"n":1,}'])));
  assert.deepEqual(results.map((item) => item.valid), [true, false]);
});

test('bundled Rust WASM provides formula fragments and preserves a text tree', () => {
  const result = JSON.parse(render_markdown('行内 $x^2$\n\n最终 AVL 树结果\n    4\n   / \\\n  2   6'));
  assert.equal(result.math[0].text, 'x^2');
  assert.match(result.html, /<pre><code/);
  assert.match(result.html, /<!--/);
});

test('bundled Rust WASM preserves automatic URL and email links', () => {
  const result = JSON.parse(render_markdown('Visit https://example.com, www.example.com and mail@example.com.'));
  assert.match(result.html, /href="https:\/\/example\.com"/);
  assert.match(result.html, /href="http:\/\/www\.example\.com"/);
  assert.match(result.html, /href="mailto:mail@example\.com"/);
});

test('bundled Rust WASM removes blockquote prefixes from multiline math', () => {
  for (const source of ['> $$\n> x^2\n> $$', '> \\[\n> x^2\n> \\]']) {
    const result = JSON.parse(render_markdown(source));
    assert.equal(result.math.length, 1);
    assert.equal(result.math[0].text.trim(), 'x^2');
  }
});

test('bundled Rust WASM renders space-padded formulas and preserves code', () => {
  const result = JSON.parse(render_markdown('$ x^2 $ and $ \\frac{1}{2} $ and `$ z $`'));
  assert.deepEqual(result.math.map((item) => item.text.trim()), ['x^2', '\\frac{1}{2}']);
  assert.match(result.html, /<code>\$ z \$<\/code>/);
});

test('bundled Rust WASM handles single-dollar blocks and indented formula continuations', () => {
  for (const source of ['$\nx^2\n$', '\\[\n\\frac{1}{2}\n\n    + x\n\\]']) {
    const result = JSON.parse(render_markdown(source));
    assert.equal(result.math.length, 1);
    assert.equal(result.math[0].display_mode, true);
    assert.doesNotMatch(result.html, /<pre>/);
  }
});

test('bundled Rust WASM keeps backticks inside formulas while protecting code spans', () => {
  const result = JSON.parse(render_markdown('$\\text{use `x`}$ and `\\[x\\]`'));
  assert.equal(result.math.length, 1);
  assert.equal(result.math[0].text, '\\text{use `x`}');
  assert.match(result.html, /<code>/);
});

test('bundled Rust WASM preserves directory trees with labeled branches', () => {
  const result = JSON.parse(render_markdown('src\n├── api\n└── web'));
  assert.match(result.html, /<pre><code/);
  assert.match(result.html, /├── api\n└── web/);
});

test('bundled Rust WASM retains dollar signs in automatic link destinations', () => {
  for (const source of ['<https://example.com/search?q=$x$>', 'https://example.com/search?q=$x$']) {
    const result = JSON.parse(render_markdown(source));
    assert.equal(result.math.length, 0);
    assert.match(result.html, /href="https:\/\/example\.com\/search\?q=\$x\$"/);
  }
});

test('bundled Rust WASM preserves angle brackets inside formulas', () => {
  for (const source of ['$x<y>z$', '\\[x<y>z\\]']) {
    const result = JSON.parse(render_markdown(source));
    assert.equal(result.math.length, 1);
    assert.equal(result.math[0].text, 'x<y>z');
  }
});
