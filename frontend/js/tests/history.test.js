import test from 'node:test';
import assert from 'node:assert/strict';
import { JSDOM } from 'jsdom';
import { createHistoryPanel } from '../history.js';

function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((accept, fail) => { resolve = accept; reject = fail; });
  return { promise, resolve, reject };
}

const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const versions = { versions: [{ version: 1, title: '<img src=x>', created_at: '2026-01-01T00:00:00Z' }], total: 1 };
const changes = { from_version: 1, to_version: 2, from_title: '<old>', to_title: '<new>', changes: [{ kind: 'insert', text: '<script>bad()</script>' }] };

function fixture({ request, restore = async () => {} }) {
  const dom = new JSDOM(`<!doctype html><button id="btnHistory">history</button>
    <section id="historyPanel" class="hidden"><button id="btnCloseHistory">close</button>
    <p id="historyStatus"></p><ul id="historyVersions"></ul>
    <button id="btnHistoryPrevious">previous</button><button id="btnHistoryNext">next</button>
    <pre id="historyDiff"></pre><button id="btnRestoreVersion">restore</button></section>`);
  const { document } = dom.window;
  const doc = { id: 'document-id', version: 2 };
  dom.window.confirm = () => true;
  const panel = createHistoryPanel({ document, getContext: () => ({ document: doc, token: 'token', generation: 1 }), request, restore, canRestore: () => true });
  return { dom, document, panel, element: id => document.getElementById(id) };
}

async function selectVersion(view) {
  view.element('btnHistory').click();
  await tick();
  view.element('historyVersions').querySelector('button').click();
  await tick();
}

test('history renders untrusted content as text and supports Escape focus', async () => {
  const view = fixture({ request: async url => url.includes('/diff') ? changes : versions });
  await selectVersion(view);
  assert.match(view.element('historyVersions').textContent, /<img/);
  assert.equal(view.element('historyVersions').querySelector('img'), null);
  assert.match(view.element('historyDiff').textContent, /<script>/);
  assert.equal(view.element('historyDiff').querySelector('script'), null);
  view.element('historyPanel').dispatchEvent(new view.dom.window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
  assert.equal(view.element('historyPanel').classList.contains('hidden'), true);
  assert.equal(view.document.activeElement, view.element('btnHistory'));
});

test('editing invalidates an in-flight comparison', async () => {
  const comparison = deferred();
  const view = fixture({ request: url => url.includes('/diff') ? comparison.promise : Promise.resolve(versions) });
  view.element('btnHistory').click();
  await tick();
  view.element('historyVersions').querySelector('button').click();
  view.panel.invalidate();
  comparison.resolve(changes);
  await tick();
  assert.equal(view.element('historyDiff').textContent, '');
  assert.equal(view.element('btnRestoreVersion').disabled, true);
  assert.match(view.element('historyStatus').textContent, /文档已变化/);
});

test('a closed panel does not let an earlier restore failure alter a reopened panel', async () => {
  const operation = deferred();
  const view = fixture({ request: async url => url.includes('/diff') ? changes : versions, restore: () => operation.promise });
  await selectVersion(view);
  view.element('btnRestoreVersion').click();
  view.element('btnCloseHistory').click();
  view.element('btnHistory').click();
  await tick();
  const status = view.element('historyStatus').textContent;
  operation.reject(new Error('old operation'));
  await tick();
  assert.equal(view.element('historyStatus').textContent, status);
  assert.equal(view.element('btnRestoreVersion').disabled, true);
});

test('retry after an uncertain restore failure reuses its operation ID', async () => {
  const ids = [];
  const view = fixture({ request: async url => url.includes('/diff') ? changes : versions,
    restore: async (_context, _version, id) => { ids.push(id); if (ids.length === 1) throw new Error('network'); } });
  await selectVersion(view);
  view.element('btnRestoreVersion').click();
  await tick();
  view.element('btnRestoreVersion').click();
  await tick();
  assert.equal(ids.length, 2);
  assert.equal(ids[0], ids[1]);
  assert.equal(view.element('historyPanel').classList.contains('hidden'), true);
});
