// 将耗时解析放在独立线程。加载失败时调用方可以继续使用原有预览和检查。
export function createDocumentRuntime({ WorkerClass = globalThis.Worker } = {}) {
  let worker;
  let failure;
  let sequence = 0;
  const pending = new Map();

  function fail(error) {
    failure = error instanceof Error ? error : new Error(String(error));
    worker?.terminate();
    worker = null;
    for (const entry of pending.values()) {
      clearTimeout(entry.timeout);
      entry.reject(failure);
    }
    pending.clear();
  }

  function request(type, source) {
    if (failure) return Promise.reject(failure);
    if (!worker) {
      try {
        if (!WorkerClass) throw new Error('浏览器不支持文档检查线程');
        worker = new WorkerClass(new URL('./document-worker.js', import.meta.url), { type: 'module' });
        worker.addEventListener('message', ({ data }) => {
          const entry = pending.get(data.id);
          if (!entry) return;
          pending.delete(data.id);
          clearTimeout(entry.timeout);
          if (data.error) entry.reject(new Error(data.error));
          else entry.resolve(data.result);
        });
        worker.addEventListener('error', () => fail(new Error('文档检查线程加载失败')));
        worker.addEventListener('messageerror', () => fail(new Error('文档检查线程通信失败')));
      } catch (error) {
        fail(error);
        return Promise.reject(failure);
      }
    }
    return new Promise((resolve, reject) => {
      const id = ++sequence;
      const timeout = setTimeout(() => fail(new Error('文档分析超时')), 30000);
      pending.set(id, { resolve, reject, timeout });
      try {
        worker.postMessage({ id, type, source });
      } catch (error) {
        fail(error);
      }
    });
  }

  return {
    render: (source) => request('render', source),
    analyze: (source) => request('analyze', source),
    destroy: () => fail(new Error('文档分析已关闭')),
  };
}

// 仅替换 Rust 生成的注释，最终 HTML 仍须由 DOMPurify 完整净化。
export function renderMathFragments(result, document, katex) {
  const template = document.createElement('template');
  template.innerHTML = result.html;
  const walker = document.createTreeWalker(template.content, 128);
  const markers = [];
  while (walker.nextNode()) markers.push(walker.currentNode);
  for (const marker of markers) {
    if (!marker.data.startsWith(result.marker_prefix)) continue;
    const index = marker.data.slice(result.marker_prefix.length);
    if (!/^(0|[1-9]\d*)$/.test(index)) continue;
    const fragment = result.math[Number(index)];
    if (!fragment) continue;
    const node = document.createElement('span');
    node.innerHTML = result.math_html?.[Number(index)] ?? katex.renderToString(fragment.text, {
      displayMode: fragment.display_mode,
      throwOnError: false,
      trust: false,
      maxExpand: 1000,
      maxSize: 20,
    });
    marker.replaceWith(node);
  }
  return template.innerHTML;
}
