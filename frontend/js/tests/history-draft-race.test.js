import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { JSDOM } from 'jsdom';

test('history restore keeps a pending local draft available while requests are in flight', async () => {
  const html = readFileSync(new URL('../../index.html', import.meta.url), 'utf8');
  const dom = new JSDOM(html, { url: 'http://localhost/', pretendToBeVisual: true });
  const { window } = dom;
  const previous = {};
  for (const key of ['window', 'document', 'localStorage', 'sessionStorage', 'fetch']) previous[key] = globalThis[key];
  Object.assign(globalThis, { window, document: window.document, localStorage: window.localStorage, sessionStorage: window.sessionStorage });
  window.confirm = () => true;
  window.sessionStorage.setItem('mce_token', 'test-token');
  window.sessionStorage.setItem('mce_user', JSON.stringify({ id: 'user-1', username: 'alice' }));
  const draftKey = 'markdown-editor:draft:user-1:doc-1:old-session';
  const draft = { user_id: 'user-1', doc_id: 'doc-1', edit_session_id: 'old-session', base_version: 2,
    title: 'draft title', content: 'local draft', local_revision: 1, recorded_at: new Date().toISOString() };
  window.localStorage.setItem(draftKey, JSON.stringify(draft));
  let serverDoc = { id: 'doc-1', title: 'current', content: 'cloud', version: 2, updated_at: new Date().toISOString() };
  let finishRestore;
  const response = (body) => new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });
  globalThis.fetch = window.fetch = async (url, init = {}) => {
    const path = String(url);
    if (path.includes('/history/1/restore')) {
      return new Promise((resolve) => {
        finishRestore = () => {
          serverDoc = { ...serverDoc, title: 'old', content: 'historic', version: 3 };
          resolve(response({ id: 'doc-1', version: 3, updated_at: serverDoc.updated_at }));
        };
      });
    }
    if (path.includes('/history/1/diff')) return response({ from_version: 1, to_version: 2, from_title: 'old', to_title: 'current', changes: [] });
    if (path.includes('/history?')) return response({ versions: [{ version: 1, title: 'old', created_at: serverDoc.updated_at }], total: 1 });
    if (path.includes('/documents/doc-1')) return response(serverDoc);
    if (path.includes('/documents')) return response({ documents: [serverDoc], total: 1 });
    throw new Error(`unexpected request ${path} ${init.method}`);
  };
  const waitFor = async (condition) => {
    for (let attempt = 0; attempt < 100; attempt += 1) {
      if (condition()) return;
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    throw new Error('等待界面状态超时');
  };
  try {
    const moduleUrl = new URL('../app.js', import.meta.url);
    await import(`${moduleUrl.href}?draft-race=${Date.now()}`);
    const doc = window.document;
    await waitFor(() => !doc.getElementById('btnHistory').disabled && !doc.getElementById('draftBanner').classList.contains('hidden'));
    doc.getElementById('btnHistory').click();
    await waitFor(() => doc.querySelector('#historyVersions button'));
    doc.querySelector('#historyVersions button').click();
    await waitFor(() => !doc.getElementById('btnRestoreVersion').disabled);
    doc.getElementById('btnRestoreVersion').click();
    await waitFor(() => typeof finishRestore === 'function');
    assert.equal(doc.getElementById('btnRestoreDraft').disabled, true);
    assert.equal(doc.getElementById('btnDiscardDraft').disabled, true);
    doc.getElementById('btnRestoreDraft').dispatchEvent(new window.Event('click'));
    assert.equal(doc.getElementById('docContent').value, 'cloud');
    assert.equal(JSON.parse(window.localStorage.getItem(draftKey)).content, 'local draft');
    finishRestore();
    await waitFor(() => doc.getElementById('docContent').value === 'historic');
    assert.equal(doc.getElementById('btnRestoreDraft').disabled, false);
    assert.equal(doc.getElementById('draftBanner').classList.contains('hidden'), false);
    assert.equal(JSON.parse(window.localStorage.getItem(draftKey)).content, 'local draft');
  } finally {
    Object.assign(globalThis, previous);
    window.close();
  }
});
