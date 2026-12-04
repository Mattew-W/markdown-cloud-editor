/** Version history panel. All document content is inserted as text. */
export function createHistoryPanel({ document, getContext, request, canRestore, restore, onAuthError }) {
  const button = document.getElementById('btnHistory');
  const panel = document.getElementById('historyPanel');
  const closeButton = document.getElementById('btnCloseHistory');
  const status = document.getElementById('historyStatus');
  const list = document.getElementById('historyVersions');
  const previous = document.getElementById('btnHistoryPrevious');
  const next = document.getElementById('btnHistoryNext');
  const diff = document.getElementById('historyDiff');
  const restoreButton = document.getElementById('btnRestoreVersion');
  if (![button, panel, closeButton, status, list, previous, next, diff, restoreButton].every(Boolean)) {
    return { setEditable() {}, invalidate() {} };
  }

  const pageSize = 20;
  let panelContext = null;
  let requestId = 0;
  let offset = 0;
  let selected = null;
  let diffPending = false;
  let pendingRestore = null;
  let busy = false;

  function current(context) {
    const now = getContext();
    return Boolean(context && context === panelContext && now && context.document === now.document && context.token === now.token
      && context.generation === now.generation);
  }

  function close() {
    const wasOpen = !panel.classList.contains('hidden');
    requestId += 1;
    panelContext = null;
    selected = null;
    diffPending = false;
    panel.classList.add('hidden');
    list.replaceChildren();
    diff.replaceChildren();
    restoreButton.disabled = true;
    if (wasOpen && !button.disabled) button.focus({ preventScroll: true });
  }

  function fail(error, context) {
    if (!current(context)) return;
    if (onAuthError?.(error)) return;
    status.textContent = `操作未完成：${error.message || '请稍后重试'}`;
  }

  async function loadPage(newOffset) {
    const context = panelContext;
    if (!current(context)) return close();
    const id = ++requestId;
    selected = null;
    diffPending = false;
    restoreButton.disabled = true;
    diff.replaceChildren();
    status.textContent = '正在加载版本历史…';
    try {
      const result = await request(`/documents/${context.document.id}/history?limit=${pageSize}&offset=${newOffset}`, {
        method: 'GET', token: context.token,
      });
      if (!current(context) || id !== requestId) return;
      offset = newOffset;
      list.replaceChildren();
      for (const item of result.versions) {
        const li = document.createElement('li');
        const select = document.createElement('button');
        select.type = 'button';
        select.className = 'button';
        const date = new Date(item.created_at);
        select.textContent = `v${item.version} · ${Number.isNaN(date.valueOf()) ? '未知时间' : date.toLocaleString()} · ${item.title}`;
        select.addEventListener('click', () => showDiff(item.version));
        li.append(select);
        list.append(li);
      }
      previous.disabled = offset === 0;
      next.disabled = offset + pageSize >= result.total;
      status.textContent = result.total ? `共 ${result.total} 个版本，选择版本查看差异。` : '还没有可查看的历史版本。';
    } catch (error) {
      if (id === requestId) fail(error, context);
    }
  }

  async function showDiff(version) {
    const context = panelContext;
    const id = ++requestId;
    selected = null;
    diffPending = true;
    restoreButton.disabled = true;
    diff.replaceChildren();
    status.textContent = `正在比较版本 v${version}…`;
    try {
      const result = await request(`/documents/${context.document.id}/history/${version}/diff`, {
        method: 'GET', token: context.token,
      });
      if (!current(context) || id !== requestId) return;
      diffPending = false;
      if (result.from_title !== result.to_title) {
        const titles = document.createElement('span');
        titles.textContent = `历史标题：${result.from_title}\n当前标题：${result.to_title}\n\n`;
        diff.append(titles);
      }
      for (const change of result.changes) {
        const line = document.createElement('span');
        line.className = `history-${['equal', 'insert', 'delete'].includes(change.kind) ? change.kind : 'equal'}`;
        line.textContent = change.text;
        diff.append(line);
      }
      selected = { version, comparedVersion: result.to_version };
      restoreButton.disabled = false;
      status.textContent = `历史版本 v${result.from_version} 与云端版本 v${result.to_version} 的差异。`;
    } catch (error) {
      if (id === requestId) {
        diffPending = false;
        fail(error, context);
      }
    }
  }

  button.addEventListener('click', () => {
    panelContext = getContext();
    if (!panelContext) return;
    panel.classList.remove('hidden');
    closeButton.focus({ preventScroll: true });
    void loadPage(0);
  });
  closeButton.addEventListener('click', close);
  panel.addEventListener('keydown', event => {
    if (event.key === 'Escape') close();
  });
  previous.addEventListener('click', () => void loadPage(Math.max(0, offset - pageSize)));
  next.addEventListener('click', () => void loadPage(offset + pageSize));
  restoreButton.addEventListener('click', async () => {
    const context = panelContext;
    if (busy || !selected || !current(context)) return;
    if (!canRestore(context) || context.document.version !== selected.comparedVersion) {
      status.textContent = '请先完成当前文档的同步，再重新查看差异。';
      return;
    }
    if (!document.defaultView.confirm(`将版本 v${selected.version} 恢复为新的云端版本？`)) return;
    if (!current(context) || !selected || !canRestore(context)
      || context.document.version !== selected.comparedVersion) return;
    const key = `${context.document.id}:${selected.version}:${selected.comparedVersion}`;
    if (!pendingRestore || pendingRestore.key !== key) {
      pendingRestore = { key, operationId: document.defaultView.crypto.randomUUID() };
    }
    busy = true;
    restoreButton.disabled = true;
    status.textContent = '正在恢复历史版本…';
    try {
      await restore(context, selected.version, pendingRestore.operationId);
      pendingRestore = null;
      if (current(context)) close();
    } catch (error) {
      if (current(context)) {
        fail(error, context);
        restoreButton.disabled = !selected;
      }
    } finally {
      busy = false;
    }
  });

  return {
    setEditable(editable) {
      button.disabled = !editable;
      if (!editable || (panelContext && !current(panelContext))) close();
    },
    invalidate() {
      if (panelContext && (selected || diffPending)) {
        requestId += 1;
        selected = null;
        diffPending = false;
        diff.replaceChildren();
        restoreButton.disabled = true;
        status.textContent = '文档已变化，请重新查看差异。';
      }
    },
  };
}
