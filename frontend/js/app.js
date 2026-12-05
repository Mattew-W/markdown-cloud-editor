/**
 * app.js —— 前端应用总控模块 (M1 协调装配)
 *
 * 职责：
 * 1. 认证管理与会话状态维护 (JWT 存储与更新)
 * 2. 协调 editor.js (编辑器 UI)、api.js (网络出口)、sync.js (7 状态同步状态机)、drafts.js (离线草稿)
 * 3. 冲突解决弹窗与草稿恢复引导
 */

import { apiFetch, ApiError, AuthError, VersionConflictError } from './api.js';
import { createEditor, createMathExtension, insertMathTemplate, prepareMarkdownForPreview } from './editor.js';
import { SyncEngine, SyncState } from './sync.js';
import * as drafts from './drafts.js';
import { createDocumentChecker } from './document-check.js';
import { createHistoryPanel } from './history.js';
import { createDocumentRuntime, renderMathFragments } from './document-runtime.js';

const DOCUMENT_PAGE_SIZE = 100;

// DOM 元素引用
const el = {
  titleInput: document.getElementById('docTitle'),
  contentInput: document.getElementById('docContent'),
  previewContainer: document.getElementById('preview'),
  syncBadge: document.getElementById('syncBadge'),
  statusText: document.getElementById('statusText'),
  docInfo: document.getElementById('docInfo'),
  statChars: document.getElementById('statChars'),
  docList: document.getElementById('docList'),
  docCount: document.getElementById('docCount'),
  btnNewDoc: document.getElementById('btnNewDoc'),
  btnSaveNow: document.getElementById('btnSaveNow'),
  btnDeleteDoc: document.getElementById('btnDeleteDoc'),
  btnDownloadMarkdown: document.getElementById('btnDownloadMarkdown'),
  userInfo: document.getElementById('userInfo'),
  btnAuthToggle: document.getElementById('btnAuthToggle'),

  // 存储失败横幅（SYNC.md §9.8）
  storageBanner: document.getElementById('storageBanner'),
  storageMessage: document.getElementById('storageMessage'),
  btnDownloadFromBanner: document.getElementById('btnDownloadFromBanner'),

  // 认证弹窗
  authModal: document.getElementById('authModal'),
  authModalTitle: document.getElementById('authModalTitle'),
  authForm: document.getElementById('authForm'),
  authUsername: document.getElementById('authUsername'),
  authPassword: document.getElementById('authPassword'),
  authError: document.getElementById('authError'),
  btnAuthSubmit: document.getElementById('btnAuthSubmit'),
  btnAuthSwitch: document.getElementById('btnAuthSwitch'),
  btnAuthClose: document.getElementById('btnAuthClose'),

  // 冲突解决弹窗
  conflictModal: document.getElementById('conflictModal'),
  serverVersionText: document.getElementById('serverVersionText'),
  localVersionText: document.getElementById('localVersionText'),
  btnConflictReload: document.getElementById('btnConflictReload'),
  btnConflictOverwrite: document.getElementById('btnConflictOverwrite'),

  // 草稿恢复条
  draftBanner: document.getElementById('draftBanner'),
  draftTimestamp: document.getElementById('draftTimestamp'),
  btnRestoreDraft: document.getElementById('btnRestoreDraft'),
  btnDiscardDraft: document.getElementById('btnDiscardDraft'),
};

// 全局应用状态
const state = {
  user: null,       // { id, username }
  token: null,      // JWT string
  currentDoc: null, // { id, title, content, version }
  documents: [],    // Document summaries
  documentPage: 0,
  documentTotal: 0,
  documentListRequest: 0,
  isRegisterMode: false,
  pendingConflict: null,
  pendingDraft: null,
  sessionGeneration: 0,
  documentRequest: 0,
};

const mathButtons = document.querySelectorAll('[data-math-template]');
mathButtons.forEach((button) => {
  button.addEventListener('pointerdown', (event) => event.preventDefault());
  button.addEventListener('click', () => insertMathTemplate(el.contentInput, button.dataset.mathTemplate));
});

if (window.marked && window.markedKatex && window.katex) {
  window.marked.use(window.markedKatex({ nonStandard: true, throwOnError: false, trust: false, maxExpand: 1000, maxSize: 20 }));
  window.marked.use(createMathExtension(window.katex));
}

const documentRuntime = createDocumentRuntime();
let previewTimer;
let previewRequests = [];
function parsePreview(text) {
  return new Promise((resolve, reject) => {
    previewRequests.push({ resolve, reject });
    clearTimeout(previewTimer);
    previewTimer = setTimeout(async () => {
      const requests = previewRequests;
      previewRequests = [];
      try {
        let html;
        try {
          const result = await documentRuntime.render(text);
          html = renderMathFragments(result, document, window.katex);
        } catch {
          html = window.marked.parse(prepareMarkdownForPreview(text));
        }
        requests.forEach(({ resolve: complete }) => complete(html));
      } catch (error) {
        requests.forEach(({ reject: fail }) => fail(error));
      }
    }, 80);
  });
}

// 1. 初始化编辑器组件
const editor = createEditor({
  titleInput: el.titleInput,
  contentInput: el.contentInput,
  previewElement: el.previewContainer,
  parseMarkdown: window.marked && window.DOMPurify
    ? (window.katex ? parsePreview : (text) => window.marked.parse(prepareMarkdownForPreview(text))) : null,
  sanitizeHtml: window.marked && window.DOMPurify ? (html) => window.DOMPurify.sanitize(html) : null,
});

const checker = createDocumentChecker({
  document,
  input: el.contentInput,
  marked: window.marked,
  katex: window.katex,
  analyzeDocument: (source) => documentRuntime.analyze(source),
  getDocument: () => state.currentDoc,
  checkJson: (blocks) => apiFetch('/checks/json', {
    method: 'POST',
    token: state.token,
    body: { blocks },
  }),
});

// 2. 初始化同步引擎
const syncEngine = new SyncEngine({
  onStateChange: (syncState, payload) => {
    updateSyncBadge(syncState, payload);
  },
  onConflict: (conflictData) => {
    state.pendingConflict = conflictData;
    el.serverVersionText.textContent = `v${conflictData.serverVersion}`;
    el.localVersionText.textContent = `v${conflictData.clientVersion}`;
    el.conflictModal.classList.remove('hidden');
  },
  onError: (err) => {
    // 阻塞态（冲突 / 需登录 / 校验失败）的状态行由 updateSyncBadge 写成
    // **可操作的提示**（例如"版本冲突：云端 v7 / 本地 v5"）。此处若无条件
    // 覆盖成"错误: xxx"，用户看到的是原始异常文本，专用处置提示当次即被抹掉
    // （违反 SYNC §4.4：不得用泛化文案替代状态说明）。
    if (!syncEngine.isBlocked()) {
      el.statusText.textContent = `错误: ${err.message || '操作失败'}`;
    }
    handleExpiredSession(err);
  },
  onSaveSuccess: (resp) => {
    el.statusText.textContent = `云端保存成功 (v${resp.version})`;
    if (state.currentDoc) {
      state.currentDoc.version = resp.version;
      el.docInfo.textContent = `版本: v${resp.version}`;
    }
    loadDocumentList();
  },
  // 【新增】本地备份失败（SYNC.md §9.8 / 验收项 T10）。
  //
  // 原实现里存储失败只被 console.warn 吞掉，界面照常显示"已在本地备份"，
  // 用户据此判断"内容安全了"并关闭浏览器 → **内容丢失**。
  // 现在必须显式告知，并提供 Markdown 下载兜底。
  onStorageFailure: (info) => {
    // 文案必须按 INTERFACES §2.5 的四种 reason 分别给出，
    // 不能把原始 reason 码（quota/unavailable/...）直接丢给用户 ——
    // 用户看不懂 quota，也区分不出"浏览器禁用存储"与"空间不足"。
    // DraftStorageError.messageFor 是契约规定的唯一文案来源。
    const text = drafts.DraftStorageError.messageFor(info.reason);
    el.storageMessage.textContent = `${text}。内容目前只在内存中，请立即下载 Markdown，或保持页面不关闭。`;
    el.storageBanner.classList.remove('hidden');
    el.statusText.textContent = text;
  },
  // 【新增】云端文档已不可用（SYNC.md §6 分支 ④）。
  onCloudUnavailable: (info) => {
    el.statusText.textContent = '云端文档已不可用，可另存为新文档';
    el.storageBanner.classList.remove('hidden');
    el.storageMessage.textContent = '云端文档已不可用，本地内容仍保留，可下载后另存为新文档。';
  },
});

let restoringDocument = null;
const history = createHistoryPanel({
  document,
  getContext: () => state.currentDoc && state.token ? {
    document: state.currentDoc,
    token: state.token,
    generation: state.sessionGeneration,
  } : null,
  request: apiFetch,
  onAuthError: handleExpiredSession,
  canRestore: (context) => {
    const value = editor.getValue();
    return !restoringDocument && state.currentDoc === context.document
      && state.token === context.token && state.sessionGeneration === context.generation
      && syncEngine.state === SyncState.SYNCED && syncEngine.docId === context.document.id
      && syncEngine.baseVersion === context.document.version
      && syncEngine.localRevision === syncEngine.ackedRevision
      && !syncEngine.hasPending(context.document.id)
      && value.title === syncEngine.currentTitle && value.content === syncEngine.currentContent;
  },
  restore: async (context, version, operationId) => {
    const doc = context.document;
    const original = editor.getValue();
    const originalRevision = syncEngine.localRevision;
    restoringDocument = doc;
    updateDocumentControls();
    try {
      await apiFetch(`/documents/${doc.id}/history/${version}/restore`, {
        method: 'POST', token: context.token,
        body: { expected_version: doc.version, operation_id: operationId },
      });
      if (state.currentDoc !== doc || state.sessionGeneration !== context.generation) return;
      const restored = await apiFetch(`/documents/${doc.id}`, { method: 'GET', token: context.token });
      if (state.currentDoc !== doc || state.sessionGeneration !== context.generation) return;
      const current = editor.getValue();
      if (syncEngine.localRevision !== originalRevision || current.title !== original.title || current.content !== original.content) {
        throw new Error('当前内容已变化，请保留本地内容并重新检查云端版本。');
      }
      if (!syncEngine.initSession(state.user.id, context.token, restored)) {
        throw new Error('无法保存当前本地草稿，请重试。');
      }
      state.currentDoc = restored;
      editor.setValues({ title: restored.title, content: restored.content });
      el.docInfo.textContent = `版本: v${restored.version}`;
      el.statChars.textContent = `${restored.content.length} 字符`;
      el.statusText.textContent = `已恢复为版本 v${restored.version}`;
      await loadDocumentList();
    } finally {
      restoringDocument = null;
      updateDocumentControls();
    }
  },
});

/**
 * 下载当前内容为 Markdown 文件（SYNC.md §9.8 的兜底手段）。
 *
 * 存储失败时内存内容是最后一道防线，必须提供一条把它取出来的路。
 */
function downloadMarkdown() {
  const { title, content } = editor.getValue();
  const blob = new Blob([content], { type: 'text/markdown;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = `${(title.trim() || '未命名文档').replace(/[\\/:*?"<>|]/g, '_')}.md`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  // 立即释放会让部分浏览器来不及开始下载，延后一拍。
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function updateDocumentControls() {
  const hasDocument = Boolean(state.currentDoc && state.token);
  const editable = hasDocument && state.currentDoc !== restoringDocument;
  checker.setEditable(editable);
  history.setEditable(hasDocument);
  mathButtons.forEach((button) => { button.disabled = !editable; });
  el.titleInput.readOnly = !editable;
  el.contentInput.readOnly = !editable;
  el.btnSaveNow.disabled = !editable;
  el.btnDeleteDoc.disabled = !editable;
  el.btnRestoreDraft.disabled = !editable;
  el.btnDiscardDraft.disabled = !editable;
  el.btnDownloadMarkdown.disabled = !state.currentDoc;
  el.contentInput.placeholder = state.currentDoc ? '在这里写下 Markdown…' : '新建或选择一篇文档，开始写作。';
  if (!state.currentDoc) {
    el.titleInput.placeholder = '未打开文档';
    el.syncBadge.className = 'sync-badge';
    el.syncBadge.textContent = '未打开文档';
    el.statChars.textContent = '0 字符';
    el.docInfo.textContent = '版本: -';
  } else {
    el.titleInput.placeholder = '未命名文档';
  }
}

// 监听编辑器输入，通知同步引擎
editor.onInput(({ title, content }) => {
  if (el.contentInput.readOnly) return;
  checker.invalidate();
  history.invalidate();
  el.statChars.textContent = `${content.length} 字符`;
  syncEngine.onInput(title, content);
});

// 3. 状态徽章渲染
function updateSyncBadge(syncState, payload = {}) {
  el.syncBadge.className = 'sync-badge';

  switch (syncState) {
    case SyncState.SYNCED:
      el.syncBadge.classList.add('badge-synced');
      el.syncBadge.textContent = '✓ 已同步';
      el.statusText.textContent = '所有更改已同步至云端';
      break;
    case SyncState.DIRTY:
      el.syncBadge.classList.add('badge-dirty');
      if (payload.storageOk === false) {
        el.syncBadge.textContent = '⚠ 本地备份失败';
        el.statusText.textContent = payload.message || '本地备份失败';
      } else if (payload.draftPending) {
        el.syncBadge.textContent = '• 等待本地备份';
        el.statusText.textContent = '正在准备本地草稿';
      } else {
        el.syncBadge.textContent = '• 本地已备份';
        el.statusText.textContent = payload.message || '已在本地备份';
      }
      break;
    case SyncState.SAVING:
      el.syncBadge.classList.add('badge-saving');
      el.syncBadge.textContent = '⏳ 保存中…';
      el.statusText.textContent = '正在与云端同步…';
      break;
    case SyncState.RETRY_WAIT:
      el.syncBadge.classList.add('badge-retry');
      el.syncBadge.textContent = '⚠️ 等待重试';
      el.statusText.textContent = payload.message || '网络中断，已在本地备份，稍后重试';
      break;
    case SyncState.AUTH_REQUIRED:
      el.syncBadge.classList.add('badge-dirty');
      el.syncBadge.textContent = '🔒 需要登录';
      el.statusText.textContent = '登录已失效，草稿已在本地备份，请重新登录';
      break;
    case SyncState.CONFLICT:
      el.syncBadge.classList.add('badge-conflict');
      el.syncBadge.textContent = '✕ 版本冲突';
      el.statusText.textContent = '检测到并发编辑冲突';
      break;
    case SyncState.INVALID:
      el.syncBadge.classList.add('badge-invalid');
      el.syncBadge.textContent = '✕ 校验错误';
      el.statusText.textContent = payload.error || '文档内容不合规';
      break;
  }
}

// 4. 文档管理逻辑
async function loadDocumentList(page = state.documentPage) {
  if (!state.token) return;
  const token = state.token;
  const generation = state.sessionGeneration;
  const request = ++state.documentListRequest;
  const offset = page * DOCUMENT_PAGE_SIZE;

  try {
    const data = await apiFetch(`/documents?limit=${DOCUMENT_PAGE_SIZE}&offset=${offset}`, {
      method: 'GET',
      token,
    });

    if (state.sessionGeneration !== generation || state.documentListRequest !== request) return;
    const lastPage = Math.max(0, Math.ceil(data.total / DOCUMENT_PAGE_SIZE) - 1);
    if (page > lastPage) {
      return await loadDocumentList(lastPage);
    }
    state.documentPage = page;
    state.documents = data.documents || [];
    state.documentTotal = data.total ?? state.documents.length;
    renderDocumentList();
    return true;
  } catch (err) {
    if (state.sessionGeneration !== generation || state.documentListRequest !== request) return false;
    if (!handleExpiredSession(err)) el.statusText.textContent = `加载文档列表失败：${err.message}`;
    return false;
  }
}

function renderDocumentList() {
  const focusedDocId = document.activeElement?.closest('.doc-select')?.dataset.docId;
  el.docList.innerHTML = '';
  el.docCount.textContent = `${state.documentTotal} 篇`;
  if (state.documents.length === 0) {
    el.docList.innerHTML = '<li class="doc-item placeholder">暂无文档，点击“新建文档”开始编写</li>';
    return;
  }

  state.documents.forEach((doc) => {
    const li = document.createElement('li');
    li.className = 'doc-item';
    if (state.currentDoc && state.currentDoc.id === doc.id) {
      li.classList.add('active');
    }

    const titleSpan = document.createElement('span');
    titleSpan.className = 'doc-item-title';
    titleSpan.textContent = doc.title || '未命名文档';

    const metaSpan = document.createElement('span');
    metaSpan.className = 'doc-item-meta';
    metaSpan.textContent = `v${doc.version} · ${new Date(doc.updated_at).toLocaleTimeString()}`;

    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'doc-select';
    button.dataset.docId = doc.id;
    if (state.currentDoc?.id === doc.id) button.setAttribute('aria-current', 'page');
    button.append(titleSpan, metaSpan);
    li.appendChild(button);
    li.addEventListener('click', () => openDocument(doc.id));
    el.docList.appendChild(li);
    if (doc.id === focusedDocId) button.focus({ preventScroll: true });
  });

  if (state.documentTotal > DOCUMENT_PAGE_SIZE) {
    const navigation = document.createElement('li');
    navigation.className = 'doc-pagination';
    const page = state.documentPage;
    const totalPages = Math.ceil(state.documentTotal / DOCUMENT_PAGE_SIZE);
    for (const [label, target] of [['上一页', page - 1], ['下一页', page + 1]]) {
      const button = document.createElement('button');
      button.type = 'button';
      button.className = 'btn btn-sm';
      button.textContent = label;
      button.disabled = target < 0 || target >= totalPages;
      button.addEventListener('click', () => loadDocumentList(target));
      navigation.appendChild(button);
    }
    el.docList.appendChild(navigation);
  }
}

async function openDocument(docId) {
  if (!state.token || !syncEngine.flushDraft()) return;
  const token = state.token;
  const generation = state.sessionGeneration;
  const request = ++state.documentRequest;

  try {
    el.statusText.textContent = '正在载入文档…';

    // §8.4：若该文档还有在途或结果未知的请求，**先等待核对完成**，
    // 再建立当前编辑会话的云端写入基准。
    // 跳过这一步会用旧 base_version 发起写入，等于放弃冲突检测。
    if (syncEngine.hasPending(docId)) {
      el.statusText.textContent = '正在核对未完成的保存…';
      await syncEngine.reconcilePending(docId);
    }

    const doc = await apiFetch(`/documents/${docId}`, {
      method: 'GET',
      token,
    });

    if (state.sessionGeneration !== generation || state.documentRequest !== request) return;
    if (!syncEngine.initSession(state.user.id, token, doc)) return;
    state.currentDoc = doc;
    updateDocumentControls();
    state.pendingConflict = null;
    el.conflictModal.classList.add('hidden');
    el.storageBanner.classList.add('hidden');
    editor.setValues({ title: doc.title, content: doc.content });
    el.docInfo.textContent = `版本: v${doc.version}`;
    el.statChars.textContent = `${doc.content.length} 字符`;

    // 检查是否有未提交本地草稿 (docs/SYNC.md §4)
    checkLocalDraft(doc);

    renderDocumentList();
  } catch (err) {
    if (state.sessionGeneration !== generation || state.documentRequest !== request) return;
    if (handleExpiredSession(err)) return;
    el.statusText.textContent = `打开文档失败: ${err.message}`;
  }
}

/**
 * 检查当前文档是否有未同步的本地草稿，并按 SYNC.md §9.7 三分支处置。
 *
 * 【修过的缺陷】
 * 原实现比较 `decision === 'prompt_user'`，但 `drafts.classifyRestore`
 * 的返回值域是 `'adopt_cloud' | 'confirm' | 'conflict'` —— **'prompt_user' 根本不存在**，
 * 于是条件恒为 false，草稿横幅**永远隐藏**，用户永远看不到草稿提示，
 * 草稿"保留"但等于丢失。
 *
 * 另外原实现按 camelCase 读草稿字段（`recordedAt` / `sessionId` / `localRevision`），
 * 而 `drafts.js` 落盘用的是 **snake_case**（`recorded_at` / `edit_session_id` /
 * `local_revision`），导致取到 `undefined`。
 *
 * @param {{id: string, title: string, content: string, version: number}} serverDoc
 */
function checkLocalDraft(serverDoc) {
  if (!state.user) return;

  const draftList = drafts.listDrafts({ userId: state.user.id, docId: serverDoc.id });
  const latestDraft = draftList.find((draft) => drafts.classifyRestore(draft, serverDoc) !== 'adopt_cloud');
  if (!latestDraft) {
    el.draftBanner.classList.add('hidden');
    state.pendingDraft = null;
    return;
  }

  state.pendingDraft = latestDraft;
  // 字段名对齐 drafts.js 的 snake_case 落盘格式。
  const recordedAt = latestDraft.recorded_at;
  el.draftTimestamp.textContent = recordedAt
    ? new Date(recordedAt).toLocaleString()
    : '未知时间';
  el.draftBanner.classList.remove('hidden');
}

async function createNewDocument() {
  if (!state.token) {
    showAuthModal(false);
    return;
  }
  if (!syncEngine.flushDraft()) return;
  const token = state.token;
  const generation = state.sessionGeneration;
  const request = ++state.documentRequest;

  try {
    const doc = await apiFetch('/documents', {
      method: 'POST',
      token,
      body: {
        title: '未命名文档',
        content: '',
      },
    });

    if (state.sessionGeneration !== generation) return;
    if (state.documentRequest !== request || !syncEngine.initSession(state.user.id, token, doc)) {
      await loadDocumentList();
      return;
    }
    state.currentDoc = doc;
    updateDocumentControls();
    state.pendingConflict = null;
    state.pendingDraft = null;
    el.conflictModal.classList.add('hidden');
    el.draftBanner.classList.add('hidden');
    el.storageBanner.classList.add('hidden');
    editor.setValues({ title: doc.title, content: doc.content });
    el.docInfo.textContent = `版本: v${doc.version}`;
    el.statChars.textContent = '0 字符';
    await loadDocumentList();
  } catch (err) {
    if (state.sessionGeneration !== generation || state.documentRequest !== request) return;
    if (handleExpiredSession(err)) return;
    el.statusText.textContent = `新建文档失败: ${err.message}`;
  }
}

async function deleteCurrentDocument() {
  if (!state.currentDoc || !state.token) return;
  const doc = state.currentDoc;
  const token = state.token;
  const generation = state.sessionGeneration;

  const confirmed = confirm(`确定要永久删除文档《${doc.title}》吗？`);
  if (!confirmed || !syncEngine.flushDraft()) return;

  try {
    await apiFetch(`/documents/${doc.id}?expected_version=${doc.version}`, {
      method: 'DELETE',
      token,
    });

    if (state.sessionGeneration !== generation) return;
    if (state.currentDoc !== doc || !syncEngine.flushDraft()) {
      await loadDocumentList();
      return;
    }
    // 保留本地草稿，供其他会话恢复或下载。
    syncEngine.destroy();

    state.currentDoc = null;
    state.pendingDraft = null;
    state.pendingConflict = null;
    el.draftBanner.classList.add('hidden');
    el.storageBanner.classList.add('hidden');
    el.conflictModal.classList.add('hidden');
    updateDocumentControls();
    editor.setValues({ title: '', content: '' });
    el.statusText.textContent = '文档已删除。新建或选择一篇文档以继续。';
    el.btnNewDoc.focus({ preventScroll: true });
    await loadDocumentList();
  } catch (err) {
    if (state.sessionGeneration !== generation || state.currentDoc !== doc) return;
    if (handleExpiredSession(err)) return;
    if (err instanceof VersionConflictError) {
      alert(`删除失败：云端已被他人更新至版本 v${err.serverVersion}，请刷新后再试。`);
    } else {
      alert(`删除失败: ${err.message}`);
    }
  }
}

// 5. 冲突与草稿弹窗事件绑定
el.btnConflictReload.addEventListener('click', async () => {
  const currentDoc = state.currentDoc;
  const generation = state.sessionGeneration;
  if (currentDoc) {
    // 【修过的缺陷】原实现直接 `openDocument(state.currentDoc.id)` 重拉，
    // 绕开了 `syncEngine.resolveReload()` —— 后者才是为此设计的，
    // 它会**先刷新待写缓冲、再按三重核对丢弃本地草稿**（INTERFACES §3）。
    //
    // 绕路的后果：待写缓冲没刷新可能被稍后的清理"复活"，
    // 且本地草稿与冲突上下文不一致。
    try {
      const doc = await apiFetch(`/documents/${currentDoc.id}`, {
        method: 'GET',
        token: state.token,
      });
      if (state.sessionGeneration !== generation || state.currentDoc !== currentDoc) return;
      if (syncEngine.resolveReload(doc) === false) return;
      el.conflictModal.classList.add('hidden');
      state.pendingConflict = null;
      state.currentDoc = doc;
      editor.setValues({ title: doc.title, content: doc.content });
      el.statChars.textContent = `${doc.content.length} 字符`;
      el.docInfo.textContent = `版本: v${doc.version}`;
      el.statusText.textContent = '已采用云端版本';
    } catch (err) {
      if (state.sessionGeneration !== generation || state.currentDoc !== currentDoc) return;
      if (handleExpiredSession(err)) return;
      el.statusText.textContent = `载入云端版本失败: ${err.message}`;
    }
  }
});

el.btnConflictOverwrite.addEventListener('click', async () => {
  el.conflictModal.classList.add('hidden');
  if (state.pendingConflict) {
    const conflict = state.pendingConflict;
    state.pendingConflict = null;
    await syncEngine.resolveOverwrite(conflict.serverVersion);
  }
});

el.btnRestoreDraft.addEventListener('click', () => {
  if (state.currentDoc === restoringDocument) return;
  if (state.pendingDraft) {
    const conflict = drafts.classifyRestore(state.pendingDraft, state.currentDoc) === 'conflict';
    if (conflict) syncEngine.setState(SyncState.CONFLICT);
    editor.setValues({
      title: state.pendingDraft.title,
      content: state.pendingDraft.content,
    });
    el.statChars.textContent = `${state.pendingDraft.content.length} 字符`;
    syncEngine.onInput(state.pendingDraft.title, state.pendingDraft.content);
    if (conflict) {
      const snapshot = syncEngine.captureSnapshot();
      snapshot.expected_version = state.pendingDraft.base_version;
      syncEngine.enterConflict(snapshot, state.currentDoc.version);
    }
    el.draftBanner.classList.add('hidden');
    el.statusText.textContent = '已恢复本地草稿';
  }
});

el.btnDiscardDraft.addEventListener('click', () => {
  if (state.currentDoc === restoringDocument) return;
  if (state.pendingDraft && state.user && state.currentDoc) {
    // 字段名对齐 drafts.js 的 snake_case 落盘格式。
    const sessionId = state.pendingDraft.edit_session_id;
    const localRevision = state.pendingDraft.local_revision;
    const content = state.pendingDraft.content;

    const draftKey = drafts.buildDraftKey({
      userId: state.user.id,
      docId: state.currentDoc.id,
      sessionId,
    });
    // 三重核对：会话 / 修订号 / 内容全部相等才删除（SYNC.md §9.6）。
    drafts.discardDraft(draftKey, { sessionId, localRevision, content });
    el.draftBanner.classList.add('hidden');
    el.statusText.textContent = '已丢弃旧草稿';
  }
});

// 6. 认证流程
function showAuthModal(isRegister = false) {
  state.isRegisterMode = isRegister;
  el.authModalTitle.textContent = isRegister ? '创建账号' : '登录墨页';
  el.btnAuthSubmit.textContent = isRegister ? '创建账号' : '登录';
  el.authPassword.autocomplete = isRegister ? 'new-password' : 'current-password';
  el.btnAuthSwitch.textContent = isRegister ? '已有账号？去登录' : '没有账号？去注册';
  el.authError.classList.add('hidden');
  el.authUsername.value = '';
  el.authPassword.value = '';
  el.authModal.classList.remove('hidden');
  el.authUsername.focus();
}

function hideAuthModal() {
  el.authModal.classList.add('hidden');
}

function clearSession() {
  state.sessionGeneration += 1;
  syncEngine.destroy();
  state.token = null;
  state.user = null;
  state.currentDoc = null;
  state.pendingConflict = null;
  state.pendingDraft = null;
  state.documents = [];
  state.documentPage = 0;
  state.documentTotal = 0;
  sessionStorage.removeItem('mce_token');
  sessionStorage.removeItem('mce_user');
  el.userInfo.textContent = '未登录';
  el.btnAuthToggle.textContent = '登录';
  el.storageBanner.classList.add('hidden');
  el.draftBanner.classList.add('hidden');
  el.conflictModal.classList.add('hidden');
  editor.setValues({ title: '', content: '' });
  updateDocumentControls();
  renderDocumentList();
}

function handleExpiredSession(err) {
  if (!(err instanceof AuthError) && err?.status !== 401) return false;
  if (!state.token) return true;
  const backedUp = syncEngine.flushDraft();
  if (backedUp) {
    clearSession();
  } else {
    // Keep the only in-memory copy available for download or same-account recovery.
    state.sessionGeneration += 1;
    state.token = null;
    syncEngine.setToken(null);
    syncEngine.setState(SyncState.AUTH_REQUIRED, { storageOk: false });
    sessionStorage.removeItem('mce_token');
    sessionStorage.removeItem('mce_user');
    el.userInfo.textContent = '登录已过期';
    el.btnAuthToggle.textContent = '重新登录';
    updateDocumentControls();
  }
  const notice = backedUp ? '登录已过期，请重新登录。' : '登录已过期，本地备份失败。请用原账号登录，或关闭弹窗下载正文。';
  el.statusText.textContent = notice;
  showAuthModal(false);
  el.authError.textContent = notice;
  el.authError.classList.remove('hidden');
  return true;
}

el.btnAuthToggle.addEventListener('click', () => {
  if (state.token) {
    if (!syncEngine.flushDraft()) return;
    clearSession();
    el.statusText.textContent = '已退出登录';
  } else {
    showAuthModal(false);
  }
});

function closeAuthModal() {
  hideAuthModal();
  el.btnAuthToggle.focus();
}

el.btnAuthClose.addEventListener('click', closeAuthModal);

el.authModal.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') closeAuthModal();
});

el.btnAuthSwitch.addEventListener('click', () => {
  showAuthModal(!state.isRegisterMode);
});

el.authForm.addEventListener('submit', async (e) => {
  e.preventDefault();
  const username = el.authUsername.value.trim();
  const password = el.authPassword.value;

  el.authError.classList.add('hidden');
  el.btnAuthSubmit.disabled = true;

  const endpoint = state.isRegisterMode ? '/auth/register' : '/auth/login';

  try {
    const data = await apiFetch(endpoint, {
      method: 'POST',
      body: { username, password },
    });

    const recoverInMemory = Boolean(state.currentDoc && state.user && !state.token);
    if (recoverInMemory && state.user.id !== data.user.id) {
      el.authError.textContent = '这篇文档只有内存副本，请先用原账号登录并保存。';
      el.authError.classList.remove('hidden');
      return;
    }
    state.token = data.token;
    state.user = data.user;
    // 令牌存 sessionStorage（docs/API.md §7）
    sessionStorage.setItem('mce_token', data.token);
    sessionStorage.setItem('mce_user', JSON.stringify(data.user));

    el.userInfo.textContent = state.user.username;
    el.btnAuthToggle.textContent = '退出';
    syncEngine.setToken(state.token);

    hideAuthModal();
    updateDocumentControls();
    if (!await loadDocumentList() || recoverInMemory) return;

    if (state.documents.length > 0) {
      await openDocument(state.documents[0].id);
    } else {
      await createNewDocument();
    }
  } catch (err) {
    el.authError.textContent = err.message || '认证失败，请重试';
    el.authError.classList.remove('hidden');
  } finally {
    el.btnAuthSubmit.disabled = false;
  }
});

// 7. 工具栏动作绑定
el.btnNewDoc.addEventListener('click', createNewDocument);
el.btnSaveNow.addEventListener('click', () => syncEngine.flushSave());
el.btnDeleteDoc.addEventListener('click', deleteCurrentDocument);
el.btnDownloadMarkdown.addEventListener('click', downloadMarkdown);
el.btnDownloadFromBanner.addEventListener('click', downloadMarkdown);

window.addEventListener('beforeunload', (event) => {
  if (syncEngine.flushDraft()) return;
  event.preventDefault();
  event.returnValue = '';
});
window.addEventListener('pagehide', () => syncEngine.flushDraft());

// 手动保存快捷键（docs/SYNC.md §2.1：手动保存由 Ctrl+S / Cmd+S 触发）。
document.addEventListener('keydown', (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 's') {
    event.preventDefault();
    if (state.currentDoc && state.token) void syncEngine.flushSave();
  }
});

// 8. 启动引导
(async function initApp() {
  updateDocumentControls();
  renderDocumentList();
  const savedToken = sessionStorage.getItem('mce_token');
  const savedUser = sessionStorage.getItem('mce_user');

  if (savedToken && savedUser) {
    try {
      state.token = savedToken;
      state.user = JSON.parse(savedUser);
      el.userInfo.textContent = state.user.username;
      el.btnAuthToggle.textContent = '退出';
      syncEngine.setToken(state.token);
      if (!await loadDocumentList()) return;
      if (state.documents.length > 0) {
        await openDocument(state.documents[0].id);
      }
    } catch {
      clearSession();
      showAuthModal(false);
    }
  } else {
    showAuthModal(false);
  }
})();
