import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import http from 'node:http';
import { fileURLToPath } from 'node:url';

test('serves only runtime assets and still proxies the API', async (t) => {
  const upstream = http.createServer((req, res) => res.end(req.url));
  await new Promise((resolve) => upstream.listen(0, '127.0.0.1', resolve));
  t.after(() => upstream.close());
  const root = fileURLToPath(new URL('../frontend/', import.meta.url));
  const script = fileURLToPath(new URL('./serve.mjs', import.meta.url));
  const child = spawn(process.execPath, [script, root, `http://127.0.0.1:${upstream.address().port}`, '0']);
  t.after(() => child.kill());
  const port = await new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('exit', (code) => reject(new Error(`server exited: ${code}`)));
    child.stdout.once('data', (chunk) => {
      const match = String(chunk).match(/127\.0\.0\.1:(\d+)/);
      if (match) resolve(Number(match[1]));
      else reject(new Error(`unexpected server output: ${chunk}`));
    });
  });
  const url = `http://127.0.0.1:${port}`;
  for (const asset of ['/', '/css/style.css', '/js/app.js', '/js/sync.js', '/js/document-check.js', '/vendor/marked/marked.min.js', '/vendor/katex/katex.min.js', '/vendor/katex/katex.min.css', '/vendor/katex/fonts/KaTeX_Main-Regular.woff2', '/vendor/marked-katex-extension/index.umd.js']) {
    assert.equal((await fetch(url + asset)).status, 200, asset);
  }
  for (const hidden of ['/package.json', '/package-lock.json', '/js/tests/app.test.js', '/js/README.md', '/run_tests.mjs']) {
    assert.equal((await fetch(url + hidden)).status, 404, hidden);
  }
  assert.equal(await (await fetch(url + '/api/v1/documents?limit=2')).text(), '/api/v1/documents?limit=2');
  assert.equal(await (await fetch(url + '/health')).text(), '/health');
});
