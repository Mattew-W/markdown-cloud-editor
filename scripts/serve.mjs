/**
 * w6 结项演示用同源入口（本机使用）
 *
 * 作用：把 frontend/ 静态资源与 /api/* 、/health 放在同一个 origin 上，
 * 复现 docs/ARCHITECTURE.md §10 的部署拓扑（静态 → frontend/，/api → Actix）。
 *
 * 背景：frontend/js/api.js 刻意只发相对路径（/api/v1/...），必须同源才能工作。
 *
 * 用法：node serve.mjs [静态根] [后端地址] [监听端口]
 *   默认项目 frontend/、http://127.0.0.1:8080、8081
 */
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(process.argv[2] ?? fileURLToPath(new URL('../frontend/', import.meta.url)));
const UPSTREAM = process.argv[3] ?? 'http://127.0.0.1:8080';
const PORT = Number(process.argv[4] ?? 8081);

// 只公开页面运行所需资源，测试、包清单及其他开发文件不对外提供。
const PUBLIC_FILES = new Set([
  '/index.html',
  '/css/style.css',
  '/js/api.js',
  '/js/app.js',
  '/js/drafts.js',
  '/js/document-check.js',
  '/js/editor.js',
  '/js/sync.js',
  '/vendor/dompurify/purify.min.js',
  '/vendor/marked/marked.min.js',
  '/vendor/katex/katex.min.js',
  '/vendor/katex/katex.min.css',
  '/vendor/marked-katex-extension/index.umd.js',
]);

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
  '.map': 'application/json; charset=utf-8',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
  '.ttf': 'font/ttf',
};

function sendFile(res, filePath) {
  fs.readFile(filePath, (err, data) => {
    if (err) {
      res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
      res.end('not found');
      return;
    }
    res.writeHead(200, {
      'content-type': MIME[path.extname(filePath).toLowerCase()] ?? 'application/octet-stream',
      'cache-control': 'no-store',
    });
    res.end(data);
  });
}

const server = http.createServer((req, res) => {
  let url;
  let pathname;
  try {
    url = new URL(req.url, `http://127.0.0.1:${PORT}`);
    pathname = decodeURIComponent(url.pathname);
  } catch {
    res.writeHead(400).end('bad request');
    return;
  }
  if (pathname.includes('\0')) {
    res.writeHead(400).end('bad request');
    return;
  }

  // 代理：/api/* 与 /health → Actix
  if (url.pathname.startsWith('/api/') || url.pathname === '/health') {
    const target = new URL(UPSTREAM);
    target.pathname = url.pathname;
    target.search = url.search;
    const proxyReq = http.request(
      {
        hostname: target.hostname,
        port: target.port,
        path: target.pathname + target.search,
        method: req.method,
        headers: { ...req.headers, host: target.host },
      },
      (proxyRes) => {
        res.writeHead(proxyRes.statusCode ?? 502, proxyRes.headers);
        proxyRes.pipe(res);
      },
    );
    proxyReq.on('error', (e) => {
      res.writeHead(502, { 'content-type': 'application/json; charset=utf-8' });
      res.end(JSON.stringify({ error: { code: 'BAD_GATEWAY', message: String(e.message) } }));
    });
    req.pipe(proxyReq);
    return;
  }

  // 静态：仅提供允许的文件，并防止目录穿越。
  const assetPath = pathname === '/' ? '/index.html' : pathname;
  const isKatexFont = /^\/vendor\/katex\/fonts\/KaTeX_[A-Za-z0-9-]+\.(woff2?|ttf)$/.test(assetPath);
  if (!PUBLIC_FILES.has(assetPath) && !isKatexFont) {
    res.writeHead(404).end('not found');
    return;
  }
  const filePath = path.join(ROOT, assetPath);
  const relative = path.relative(ROOT, filePath);
  if (relative === '..' || relative.startsWith('..' + path.sep) || path.isAbsolute(relative)) {
    res.writeHead(403).end('forbidden');
    return;
  }
  sendFile(res, filePath);
});

server.listen(PORT, '127.0.0.1', () => {
  console.log(`serving ${ROOT} on http://127.0.0.1:${server.address().port} (proxy -> ${UPSTREAM})`);
});
