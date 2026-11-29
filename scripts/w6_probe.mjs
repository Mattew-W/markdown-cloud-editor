/**
 * w6_probe.mjs —— W6 结项的 HTTP 层取证（T01/T02/T04/T11/T14 + 契约偏差 F-01/F-02）
 *
 * 只依赖 Node 内置模块，直接打真实 Actix + 真实 PostgreSQL。
 * 输出：逐项 PASS/FAIL + 一行 JSON 摘要（供归档引用）。
 *
 * 用法：node w6_probe.mjs http://127.0.0.1:8080
 * 退出码：0 全部符合契约；1 存在不符合项；2 服务不可用。
 */

const BASE = (process.argv[2] ?? 'http://127.0.0.1:8080').replace(/\/$/, '');
const API = `${BASE}/api/v1`;
const stamp = Date.now();
const PASSWORD = 'Correct-Horse-Battery';

const results = [];
function record(id, name, ok, detail) {
  results.push({ id, name, ok, detail });
  console.log(`  [${ok ? 'PASS' : 'FAIL'}] ${id} ${name}${detail ? ` — ${detail}` : ''}`);
}

async function call(path, { method = 'GET', token, body, raw, contentType } = {}) {
  const headers = { Accept: 'application/json', Connection: 'close' };
  if (token) headers.Authorization = `Bearer ${token}`;
  let payload;
  if (raw !== undefined) {
    headers['Content-Type'] = contentType ?? 'application/json';
    payload = raw;
  } else if (body !== undefined) {
    headers['Content-Type'] = 'application/json';
    payload = JSON.stringify(body);
  }
  const resp = await fetch(`${API}${path}`, { method, headers, body: payload });
  const text = await resp.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    json = null;
  }
  return {
    status: resp.status,
    type: resp.headers.get('content-type') ?? '',
    retryAfter: resp.headers.get('retry-after'),
    body: json,
    raw: text,
  };
}

async function main() {
  const health = await fetch(`${BASE}/health`).catch(() => null);
  if (!health || health.status !== 200) {
    console.error('后端不可用');
    process.exit(2);
  }
  const healthBody = await health.json();
  console.log(`health: ${JSON.stringify(healthBody)}`);

  // ---------------- T01 注册/登录/过期 token ----------------
  console.log('\n=== T01 注册、登录与过期 token ===');
  const ua = `w6a_${stamp}`;
  const ub = `w6b_${stamp}`;
  const regA = await call('/auth/register', { method: 'POST', body: { username: ua, password: PASSWORD } });
  record('T01-1', '注册返回 201 且带 token', regA.status === 201 && typeof regA.body?.token === 'string', `status=${regA.status}`);
  record('T01-2', '注册响应不含密码/哈希字段', !/password|hash/i.test(regA.raw), `keys=${Object.keys(regA.body ?? {}).join(',')}`);
  const tokenA = regA.body.token;
  const userA = regA.body.user;

  const loginA = await call('/auth/login', { method: 'POST', body: { username: ua, password: PASSWORD } });
  record('T01-3', '登录返回 200 且带 token', loginA.status === 200 && typeof loginA.body?.token === 'string', `status=${loginA.status}`);

  const badLogin = await call('/auth/login', { method: 'POST', body: { username: ua, password: 'wrong-password-123' } });
  record('T01-4', '错误口令返回 401 且 code=UNAUTHORIZED', badLogin.status === 401 && badLogin.body?.error?.code === 'UNAUTHORIZED', `status=${badLogin.status} code=${badLogin.body?.error?.code}`);
  record('T01-5', '401 响应含 error.request_id 且不含哈希', Boolean(badLogin.body?.error?.request_id) && !/argon2|password_hash/i.test(badLogin.raw), `request_id=${badLogin.body?.error?.request_id}`);

  const noToken = await call('/documents');
  record('T01-6', '无 token 访问受保护路由返回 401', noToken.status === 401, `status=${noToken.status}`);

  const badToken = await call('/documents', { token: 'not.a.jwt' });
  record('T01-7', '非法 token 返回 401', badToken.status === 401, `status=${badToken.status}`);

  const regB = await call('/auth/register', { method: 'POST', body: { username: ub, password: PASSWORD } });
  const tokenB = regB.body?.token;
  record('T01-8', '账号 B 注册成功', regB.status === 201, `status=${regB.status}`);

  // ---------------- T02 跨账号读改删 ----------------
  console.log('\n=== T02 跨账号读、更新、删除 ===');
  const created = await call('/documents', { method: 'POST', token: tokenA, body: { title: 'W6 跨账号样例', content: 'A 的机密正文' } });
  const docId = created.body?.id;
  record('T02-1', '创建文档 201 且 version=1', created.status === 201 && created.body?.version === 1, `status=${created.status} v=${created.body?.version}`);

  const snap = await call(`/documents/${docId}`, { token: tokenA });
  const bGet = await call(`/documents/${docId}`, { token: tokenB });
  const bPut = await call(`/documents/${docId}`, { method: 'PUT', token: tokenB, body: { title: '越权', content: '越权', expected_version: snap.body.version } });
  const bDel = await call(`/documents/${docId}?expected_version=${snap.body.version}`, { method: 'DELETE', token: tokenB });
  record('T02-2', 'B 读 A 的文档 404 + NOT_FOUND', bGet.status === 404 && bGet.body?.error?.code === 'NOT_FOUND', `status=${bGet.status}`);
  record('T02-3', 'B 用正确 version 更新仍 404', bPut.status === 404 && bPut.body?.error?.code === 'NOT_FOUND', `status=${bPut.status}`);
  record('T02-4', 'B 用正确 version 删除仍 404', bDel.status === 404 && bDel.body?.error?.code === 'NOT_FOUND', `status=${bDel.status}`);
  const afterAttack = await call(`/documents/${docId}`, { token: tokenA });
  record('T02-5', '越权后 title 未变', afterAttack.body?.title === snap.body.title, `${afterAttack.body?.title}`);
  record('T02-6', '越权后 content 未变', afterAttack.body?.content === snap.body.content, `${afterAttack.body?.content}`);
  record('T02-7', '越权后 version 未变', afterAttack.body?.version === snap.body.version, `${afterAttack.body?.version}`);
  record('T02-8', 'B 的列表不含 A 的文档', (await call('/documents', { token: tokenB })).body?.documents?.every((d) => d.id !== docId) ?? false, '');

  // ---------------- T04 同版本并发 ----------------
  console.log('\n=== T04 同版本并发更新 ===');
  const c4 = await call('/documents', { method: 'POST', token: tokenA, body: { title: '并发样例', content: 'v1' } });
  const id4 = c4.body.id;
  const [p1, p2] = await Promise.all([
    call(`/documents/${id4}`, { method: 'PUT', token: tokenA, body: { title: '并发样例', content: '赢家一', expected_version: 1 } }),
    call(`/documents/${id4}`, { method: 'PUT', token: tokenA, body: { title: '并发样例', content: '赢家二', expected_version: 1 } }),
  ]);
  const codes = [p1.status, p2.status].sort((a, b) => a - b);
  const winner = p1.status === 200 ? '赢家一' : '赢家二';
  const loser = p1.status === 409 ? p1 : p2;
  record('T04-1', '状态码集合为 {200,409}', codes[0] === 200 && codes[1] === 409, codes.join(','));
  record('T04-2', '胜者 version=2', (p1.status === 200 ? p1 : p2).body?.version === 2, '');
  record('T04-3', '409 含 server_version=2', loser.body?.error?.details?.server_version === 2, JSON.stringify(loser.body?.error?.details));
  const final4 = await call(`/documents/${id4}`, { token: tokenA });
  record('T04-4', '最终行等于胜者内容', final4.body?.content === winner, `实际 ${final4.body?.content}`);
  record('T04-5', '最终 version=2', final4.body?.version === 2, `实际 ${final4.body?.version}`);

  // ---------------- T11 错误码 ----------------
  console.log('\n=== T11 401/409/413/429/5xx ===');
  const stale = await call(`/documents/${id4}`, { method: 'PUT', token: tokenA, body: { title: 'x', content: 'x', expected_version: 1 } });
  record('T11-1', '旧版本更新 409 + VERSION_CONFLICT', stale.status === 409 && stale.body?.error?.code === 'VERSION_CONFLICT', `status=${stale.status}`);
  const tooBig = await call('/documents', { method: 'POST', token: tokenA, body: { title: '超限', content: 'a'.repeat(262145) } });
  record('T11-2', '正文 262145 字节返回 413 + PAYLOAD_TOO_LARGE', tooBig.status === 413 && tooBig.body?.error?.code === 'PAYLOAD_TOO_LARGE', `status=${tooBig.status} code=${tooBig.body?.error?.code}`);

  // F-01：JSON 请求体 > 2 MiB
  const hugeField = 'b'.repeat(2 * 1024 * 1024 + 1000);
  const overflow = await call('/documents', { method: 'POST', token: tokenA, raw: `{"title":"json overflow","content":"${hugeField}"}` });
  record(
    'T11-3',
    'JSON 请求体 >2MiB 返回 413 + PAYLOAD_TOO_LARGE（docs/API.md §6）',
    overflow.status === 413 && overflow.body?.error?.code === 'PAYLOAD_TOO_LARGE',
    `status=${overflow.status} code=${overflow.body?.error?.code ?? '(无 JSON error)'}`,
  );

  // 429：连续登录触发限流（5 次/60 秒，与注册共用预算）
  let rateLimited = null;
  for (let i = 0; i < 8; i += 1) {
    const r = await call('/auth/login', { method: 'POST', body: { username: ua, password: PASSWORD } });
    if (r.status === 429) {
      rateLimited = r;
      break;
    }
  }
  record('T11-4', '超限返回 429 + Retry-After', rateLimited !== null && Number(rateLimited.retryAfter) > 0, `retry-after=${rateLimited?.retryAfter}`);
  record('T11-5', '429 的 code=RATE_LIMITED', rateLimited?.body?.error?.code === 'RATE_LIMITED', `${rateLimited?.body?.error?.code}`);

  // ---------------- T14 输入与分页边界 ----------------
  console.log('\n=== T14 输入与分页边界 ===');
  const emptyTitle = await call('/documents', { method: 'POST', token: tokenA, body: { title: '   ', content: 'x' } });
  record('T14-1', '空标题 400 + BAD_REQUEST', emptyTitle.status === 400 && emptyTitle.body?.error?.code === 'BAD_REQUEST', `status=${emptyTitle.status}`);
  const limit0 = await call('/documents?limit=0', { token: tokenA });
  const limit101 = await call('/documents?limit=101', { token: tokenA });
  const negOffset = await call('/documents?offset=-1', { token: tokenA });
  record('T14-2', 'limit=0 返回 400', limit0.status === 400, `status=${limit0.status}`);
  record('T14-3', 'limit=101 返回 400', limit101.status === 400, `status=${limit101.status}`);
  record('T14-4', 'offset=-1 返回 400', negOffset.status === 400, `status=${negOffset.status}`);

  // F-02：非法 UUID 应 400 JSON
  const badUuid = await call('/documents/not-a-uuid', { token: tokenA });
  record(
    'T14-5',
    '非法 UUID 返回 400 + JSON error（docs/API.md §1）',
    badUuid.status === 400 && /application\/json/.test(badUuid.type),
    `status=${badUuid.status} type=${badUuid.type} body=${JSON.stringify(badUuid.raw).slice(0, 80)}`,
  );

  const summary = {
    base: BASE,
    total: results.length,
    passed: results.filter((r) => r.ok).length,
    failed: results.filter((r) => !r.ok).map((r) => `${r.id}:${r.name}`),
    docId,
  };
  console.log('\n=== 汇总 ===');
  console.log(JSON.stringify(summary));
  process.exit(summary.failed.length === 0 ? 0 : 1);
}

main().catch((e) => {
  console.error(e);
  process.exit(2);
});
