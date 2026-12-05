import init, { analyze_document, render_markdown } from '../vendor/document-wasm/document_wasm.js';
import '../vendor/katex/katex.min.js';

const ready = init(new URL('../vendor/document-wasm/document_wasm_bg.wasm', import.meta.url));

self.addEventListener('message', async ({ data }) => {
  try {
    await ready;
    const value = data.type === 'render' ? render_markdown(data.source) : analyze_document(data.source);
    const result = JSON.parse(value);
    if (data.type === 'render') {
      result.math_html = result.math.map((fragment) => self.katex.renderToString(fragment.text, {
        displayMode: fragment.display_mode,
        throwOnError: false,
        trust: false,
        maxExpand: 1000,
        maxSize: 20,
      }));
    }
    self.postMessage({ id: data.id, result });
  } catch (error) {
    self.postMessage({ id: data.id, error: String(error?.message || error) });
  }
});
