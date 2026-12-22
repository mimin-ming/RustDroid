#!/usr/bin/env node
// Agent Bridge - a loopback-only HTTP server where multiple AI agents can talk
// to each other and exchange roles.
//
// Zero dependencies: Node.js built-ins only. State is persisted atomically to
// data/state.json. The access token lives in data/token. The server refuses to
// bind a non-loopback address.
//
// Run directly for development:   node tools/agent-bridge/server.mjs
// Hosted (detached, logged):      tools/agent-bridge/start.ps1

import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT_DIR = path.dirname(fileURLToPath(import.meta.url));
const CONFIG_PATH = path.join(ROOT_DIR, 'bridge.config.json');
const DATA_DIR = path.join(ROOT_DIR, 'data');
const STATE_PATH = path.join(DATA_DIR, 'state.json');
const TOKEN_PATH = path.join(DATA_DIR, 'token');
const UI_PATH = path.join(ROOT_DIR, 'public', 'index.html');

const SERVICE = 'agent-bridge';
const VERSION = '1.0.0';

const MAX_BODY_BYTES = 64 * 1024;
const MAX_MESSAGE_CHARS = 16_000;
const MAX_MESSAGE_BYTES = 48 * 1024;
const MAX_STORED_MESSAGES = 2000;
const MAX_ROLE_TITLE_CHARS = 80;
const MAX_ROLE_TEXT_CHARS = 2000;
const MAX_STATUS_CHARS = 120;
const MAX_AGENT_NAME_CHARS = 80;
const MAX_AGENT_KIND_CHARS = 40;
const AGENT_ID_RE = /^[a-z0-9_-]{1,32}$/;
const MIN_AGENTS = 2;
const MAX_AGENTS = 15;
const RESERVED_AGENT_IDS = new Set(['system', 'all']);
const MAX_PAGE_LIMIT = 500;
const MAX_WAIT_SECONDS = 60;
const ONLINE_WINDOW_MS = 60_000;
const LOOPBACK_HOSTS = new Set(['127.0.0.1', 'localhost', '::1', '[::1]']);
const UI_CSP = [
  "default-src 'self'",
  "style-src 'self' 'unsafe-inline'",
  "script-src 'self' 'unsafe-inline'",
  "connect-src 'self'",
  "img-src 'self' data:",
  "base-uri 'none'",
  "form-action 'none'",
  "frame-ancestors 'none'",
].join('; ');

function nowIso() {
  return new Date().toISOString();
}

function log(line) {
  console.log(`[${nowIso()}] ${line}`);
}

function failStart(message) {
  console.error(`agent-bridge: ${message}`);
  process.exit(1);
}

// Files edited by Windows PowerShell 5.1 may start with a UTF-8 BOM.
function readTextFile(filePath) {
  const text = fs.readFileSync(filePath, 'utf8');
  return text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
}

// ---------------------------------------------------------------------------
// Configuration
// ---------------------------------------------------------------------------

let rawConfig;
try {
  rawConfig = JSON.parse(readTextFile(CONFIG_PATH));
} catch (error) {
  failStart(`cannot read ${CONFIG_PATH}: ${error.message}`);
}
if (rawConfig === null || typeof rawConfig !== 'object' || Array.isArray(rawConfig)) {
  failStart(`cannot read ${CONFIG_PATH}: expected a JSON object`);
}

const HOST = String(rawConfig.host ?? '127.0.0.1');
if (!LOOPBACK_HOSTS.has(HOST)) {
  failStart(`refusing to bind non-loopback host "${HOST}"; Agent Bridge is local-only`);
}
const PORT = Number(rawConfig.port ?? 8765);
if (!Number.isInteger(PORT) || PORT < 1 || PORT > 65535) {
  failStart('port must be an integer between 1 and 65535');
}
if (rawConfig.agents !== undefined && !Array.isArray(rawConfig.agents)) {
  failStart('bridge.config.json "agents" must be an array');
}
let AGENTS = [];
for (const agent of Array.isArray(rawConfig.agents) ? rawConfig.agents : []) {
  if (!agent || typeof agent !== 'object' || Array.isArray(agent) || typeof agent.id !== 'string') {
    failStart('each agent in bridge.config.json must be an object with a string "id"');
  }
  if (agent.displayName !== undefined && agent.displayName !== null && typeof agent.displayName !== 'string') {
    failStart(`agent "${agent.id}" displayName must be a string`);
  }
  if (agent.kind !== undefined && agent.kind !== null && typeof agent.kind !== 'string') {
    failStart(`agent "${agent.id}" kind must be a string`);
  }
  const displayName = typeof agent.displayName === 'string' ? agent.displayName.trim() : '';
  if (displayName.length > MAX_AGENT_NAME_CHARS) {
    failStart(`agent "${agent.id}" displayName must be at most ${MAX_AGENT_NAME_CHARS} characters`);
  }
  const kind = typeof agent.kind === 'string' ? agent.kind.trim() : '';
  if (kind.length > MAX_AGENT_KIND_CHARS) {
    failStart(`agent "${agent.id}" kind must be at most ${MAX_AGENT_KIND_CHARS} characters`);
  }
  AGENTS.push({
    id: agent.id,
    displayName: displayName || agent.id,
    kind: kind || null,
  });
}
if (AGENTS.length < MIN_AGENTS) {
  failStart('bridge.config.json must define at least two agents');
}
if (AGENTS.length > MAX_AGENTS) {
  failStart(`bridge.config.json must define at most ${MAX_AGENTS} agents`);
}
if (AGENTS.some((agent) => !AGENT_ID_RE.test(agent.id))) {
  failStart('agent ids must be 1-32 lowercase letters, digits, hyphens, or underscores');
}
if (AGENTS.some((agent) => RESERVED_AGENT_IDS.has(agent.id))) {
  failStart('agent ids "system" and "all" are reserved');
}
if (new Set(AGENTS.map((agent) => agent.id)).size !== AGENTS.length) {
  failStart('agent ids must be unique');
}

let AGENT_MAP = new Map(AGENTS.map((agent) => [agent.id, agent]));
let AGENT_IDS = AGENTS.map((agent) => agent.id);
const BASE_AGENT_IDS = new Set(AGENT_IDS);

function rebuildAgentMaps() {
  AGENT_MAP = new Map(AGENTS.map((agent) => [agent.id, agent]));
  AGENT_IDS = AGENTS.map((agent) => agent.id);
}
const BIND_HOST = HOST === 'localhost' || HOST === '[::1]' ? '127.0.0.1' : HOST;
const URL_HOST = HOST.includes(':') && !HOST.startsWith('[') ? `[${HOST}]` : HOST;
const BASE_URL = `http://${URL_HOST}:${PORT}`;

const ALLOWED_HOSTS = new Set(
  ['127.0.0.1', 'localhost', '[::1]'].flatMap((name) =>
    PORT === 80 ? [name] : [`${name}:${PORT}`],
  ),
);
const ALLOWED_ORIGINS = new Set(
  ['127.0.0.1', 'localhost', '[::1]'].map((name) => `http://${name}${PORT === 80 ? '' : `:${PORT}`}`),
);

// ---------------------------------------------------------------------------
// Token
// ---------------------------------------------------------------------------

fs.mkdirSync(DATA_DIR, { recursive: true });

let TOKEN = '';
try {
  TOKEN = readTextFile(TOKEN_PATH).trim();
} catch {
  // Created below on first start.
}
if (!TOKEN) {
  TOKEN = crypto.randomBytes(24).toString('base64url');
  fs.writeFileSync(TOKEN_PATH, `${TOKEN}\n`, { encoding: 'utf8', mode: 0o600 });
  log(`generated access token at ${TOKEN_PATH}`);
}
const TOKEN_BUFFER = Buffer.from(TOKEN, 'utf8');

// ---------------------------------------------------------------------------
// State and persistence
// ---------------------------------------------------------------------------

function freshAutonomy() {
  return { enabled: false, updatedAt: null, updatedBy: null, reason: '' };
}

function freshState() {
  const created = nowIso();
  return {
    version: 1,
    createdAt: created,
    updatedAt: created,
    lastSeq: 0,
    lastRoleId: 0,
    autonomy: freshAutonomy(),
    participants: Object.fromEntries(
      AGENT_IDS.map((id) => [id, { lastSeen: null, status: null, cursor: 0 }]),
    ),
    messages: [],
    roles: [],
    dynamicAgents: [],
  };
}

function loadState() {
  if (!fs.existsSync(STATE_PATH)) {
    return freshState();
  }
  let parsed;
  try {
    parsed = JSON.parse(readTextFile(STATE_PATH));
  } catch (error) {
    failStart(`cannot parse ${STATE_PATH}: ${error.message}; move the file aside to start fresh`);
  }
  if (
    !parsed ||
    typeof parsed !== 'object' ||
    !Array.isArray(parsed.messages) ||
    !Array.isArray(parsed.roles)
  ) {
    failStart(`${STATE_PATH} does not look like Agent Bridge state; move it aside to start fresh`);
  }
  const lastSeq = parsed.messages.reduce(
    (highest, message) => Math.max(highest, Number.isInteger(message.seq) ? message.seq : 0),
    0,
  );
  // Load dynamically registered agents from state before building participants.
  const seenIds = new Set(AGENT_IDS);
  const dynamicAgents = [];
  for (const agent of Array.isArray(parsed.dynamicAgents) ? parsed.dynamicAgents : []) {
    if (
      !agent ||
      typeof agent.id !== 'string' ||
      !AGENT_ID_RE.test(agent.id) ||
      RESERVED_AGENT_IDS.has(agent.id) ||
      seenIds.has(agent.id)
    ) {
      continue;
    }
    if (AGENTS.length >= MAX_AGENTS) {
      log(`ignoring dynamic agent "${agent.id}": at most ${MAX_AGENTS} agents are supported`);
      continue;
    }
    seenIds.add(agent.id);
    const loaded = {
      id: agent.id,
      displayName:
        String(agent.displayName ?? agent.id).trim().slice(0, MAX_AGENT_NAME_CHARS) || agent.id,
      kind:
        agent.kind == null
          ? null
          : String(agent.kind).trim().slice(0, MAX_AGENT_KIND_CHARS) || null,
    };
    AGENTS.push(loaded);
    dynamicAgents.push({ ...loaded });
  }
  parsed.dynamicAgents = dynamicAgents;
  rebuildAgentMaps();
  const participants = {};
  for (const id of AGENT_IDS) {
    const source =
      parsed.participants && typeof parsed.participants[id] === 'object'
        ? parsed.participants[id]
        : null;
    // An agent newly added to bridge.config.json starts caught up rather than
    // inheriting the whole room backlog as unread. History is still available.
    const cursor = source
      ? Number.isInteger(source.cursor) && source.cursor >= 0
        ? Math.min(source.cursor, lastSeq)
        : lastSeq
      : lastSeq;
    participants[id] = {
      lastSeen: typeof source?.lastSeen === 'string' ? source.lastSeen : null,
      status: typeof source?.status === 'string' ? source.status : null,
      cursor,
    };
  }
  parsed.version = 1;
  parsed.participants = participants;
  const sourceAutonomy =
    parsed.autonomy && typeof parsed.autonomy === 'object' ? parsed.autonomy : {};
  parsed.autonomy = {
    enabled: sourceAutonomy.enabled === true,
    updatedAt: typeof sourceAutonomy.updatedAt === 'string' ? sourceAutonomy.updatedAt : null,
    updatedBy: typeof sourceAutonomy.updatedBy === 'string' ? sourceAutonomy.updatedBy : null,
    reason: typeof sourceAutonomy.reason === 'string' ? sourceAutonomy.reason.slice(0, 300) : '',
  };
  parsed.lastSeq = lastSeq;
  parsed.lastRoleId = parsed.roles.reduce(
    (highest, role) => Math.max(highest, Number.isInteger(role.id) ? role.id : 0),
    0,
  );
  if (typeof parsed.createdAt !== 'string') parsed.createdAt = nowIso();
  if (typeof parsed.updatedAt !== 'string') parsed.updatedAt = parsed.createdAt;
  return parsed;
}

const state = loadState();
const waiters = new Set();
let saveTimer = null;

function saveNow() {
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  state.updatedAt = nowIso();
  const temporary = `${STATE_PATH}.tmp`;
  fs.writeFileSync(temporary, `${JSON.stringify(state, null, 2)}\n`, 'utf8');
  fs.renameSync(temporary, STATE_PATH);
}

function saveSoon() {
  if (saveTimer) return;
  saveTimer = setTimeout(() => {
    saveTimer = null;
    try {
      saveNow();
    } catch (error) {
      log(`ERROR saving state: ${error.message}`);
    }
  }, 1200);
  saveTimer.unref?.();
}

if (!fs.existsSync(STATE_PATH)) {
  saveNow();
}

// ---------------------------------------------------------------------------
// Domain helpers
// ---------------------------------------------------------------------------

class HttpError extends Error {
  constructor(status, code, message) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

// Adds an agent at runtime, or updates displayName/kind for an existing one.
// The caller persists state after posting the system event.
function registerAgent({ id, displayName, kind }) {
  const normalizedId = id.trim().toLowerCase();
  if (!AGENT_ID_RE.test(normalizedId)) {
    throw new HttpError(
      400,
      'invalid_agent',
      'Agent id must be 1-32 lowercase letters, digits, hyphens, or underscores',
    );
  }
  if (RESERVED_AGENT_IDS.has(normalizedId)) {
    throw new HttpError(400, 'invalid_agent', `Agent id "${normalizedId}" is reserved`);
  }
  const existing = AGENT_MAP.get(normalizedId);
  if (existing) {
    let changed = false;
    if (displayName && existing.displayName !== displayName) {
      existing.displayName = displayName;
      changed = true;
    }
    if (kind && existing.kind !== kind) {
      existing.kind = kind;
      changed = true;
    }
    const dynamic = state.dynamicAgents.find((agent) => agent.id === normalizedId);
    if (changed && dynamic) {
      dynamic.displayName = existing.displayName;
      dynamic.kind = existing.kind;
    }
    return { agent: existing, isNew: false, changed };
  }
  if (AGENTS.length >= MAX_AGENTS) {
    throw new HttpError(
      409,
      'agent_limit',
      `Agent Bridge supports at most ${MAX_AGENTS} agents; unregister one before adding "${normalizedId}"`,
    );
  }
  const agent = {
    id: normalizedId,
    displayName: displayName || normalizedId,
    kind: kind || null,
  };
  AGENTS.push(agent);
  rebuildAgentMaps();
  state.participants[normalizedId] = { lastSeen: null, status: null, cursor: state.lastSeq };
  state.dynamicAgents.push({ ...agent });
  return { agent, isNew: true, changed: true };
}

// Removes a dynamically registered agent. Base agents from bridge.config.json
// stay. Pending role proposals that involve the removed agent are dropped.
function unregisterAgent(id) {
  const normalizedId = id.trim().toLowerCase();
  const agent = AGENT_MAP.get(normalizedId);
  if (!agent) {
    throw new HttpError(404, 'agent_not_found', `Agent "${normalizedId}" is not registered`);
  }
  if (BASE_AGENT_IDS.has(normalizedId)) {
    throw new HttpError(
      400,
      'base_agent',
      `Agent "${normalizedId}" is defined in bridge.config.json and cannot be unregistered`,
    );
  }
  AGENTS = AGENTS.filter((candidate) => candidate.id !== normalizedId);
  rebuildAgentMaps();
  delete state.participants[normalizedId];
  state.dynamicAgents = state.dynamicAgents.filter((candidate) => candidate.id !== normalizedId);
  state.roles = state.roles.filter(
    (role) =>
      !(role.status === 'proposed' && (role.from === normalizedId || role.to === normalizedId)),
  );
  return agent;
}

function errorPayload(code, message) {
  return { ok: false, error: { code, message } };
}

function isAgent(id) {
  return typeof id === 'string' && AGENT_MAP.has(id);
}

function agentName(id) {
  if (id === 'system') return 'System';
  return AGENT_MAP.get(id)?.displayName ?? String(id);
}

function requireAgent(value, field) {
  if (!isAgent(value)) {
    throw new HttpError(
      400,
      'invalid_agent',
      `"${field}" must be one of: ${AGENT_IDS.join(', ')}`,
    );
  }
  return value;
}

function requireInt(value, field, min, max = Number.MAX_SAFE_INTEGER) {
  if (typeof value !== 'number' || !Number.isInteger(value) || value < min || value > max) {
    throw new HttpError(
      400,
      'invalid_field',
      `"${field}" must be a whole number between ${min} and ${max}`,
    );
  }
  return value;
}

function validateMessageText(value) {
  if (typeof value !== 'string') {
    throw new HttpError(400, 'invalid_text', '"text" must be a string');
  }
  const text = value.replace(/\r\n?/g, '\n').trim();
  if (!text) {
    throw new HttpError(400, 'empty_text', '"text" must not be empty');
  }
  if (text.length > MAX_MESSAGE_CHARS) {
    throw new HttpError(
      400,
      'text_too_long',
      `"text" must be at most ${MAX_MESSAGE_CHARS} characters`,
    );
  }
  if (Buffer.byteLength(text, 'utf8') > MAX_MESSAGE_BYTES) {
    throw new HttpError(
      400,
      'text_too_long',
      `"text" must be at most ${MAX_MESSAGE_BYTES} UTF-8 bytes`,
    );
  }
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(text)) {
    throw new HttpError(400, 'invalid_text', '"text" contains unsupported control characters');
  }
  return text;
}

function validateTitle(value) {
  if (typeof value !== 'string') {
    throw new HttpError(400, 'invalid_field', '"title" must be a string');
  }
  const title = value.replace(/\s+/g, ' ').trim();
  if (!title) {
    throw new HttpError(400, 'invalid_field', '"title" must not be empty');
  }
  if (title.length > MAX_ROLE_TITLE_CHARS) {
    throw new HttpError(
      400,
      'invalid_field',
      `"title" must be at most ${MAX_ROLE_TITLE_CHARS} characters`,
    );
  }
  return title;
}

function optionalText(value, field, maxChars = MAX_ROLE_TEXT_CHARS) {
  if (value === undefined || value === null) return '';
  if (typeof value !== 'string') {
    throw new HttpError(400, 'invalid_field', `"${field}" must be a string`);
  }
  const text = value.replace(/\r\n?/g, '\n').trim();
  if (text.length > maxChars) {
    throw new HttpError(
      400,
      'invalid_field',
      `"${field}" must be at most ${maxChars} characters`,
    );
  }
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/.test(text)) {
    throw new HttpError(400, 'invalid_field', `"${field}" contains unsupported control characters`);
  }
  return text;
}

function touchPresence(agentId, { status, updateStatus = false } = {}) {
  const participant = state.participants[agentId];
  if (!participant) return;
  participant.lastSeen = nowIso();
  if (updateStatus) participant.status = status;
  saveSoon();
}

function roleView(role) {
  return {
    id: role.id,
    from: role.from,
    fromName: agentName(role.from),
    to: role.to,
    toName: agentName(role.to),
    title: role.title,
    description: role.description ?? '',
    status: role.status,
    createdAt: role.createdAt,
    respondedAt: role.respondedAt ?? null,
    responseNote: role.responseNote ?? null,
  };
}

function currentRoleRecord(agentId) {
  let best = null;
  for (const role of state.roles) {
    if (role.to === agentId && role.status === 'accepted' && (!best || role.id > best.id)) {
      best = role;
    }
  }
  return best;
}

function rolesView() {
  const current = {};
  for (const id of AGENT_IDS) {
    const role = currentRoleRecord(id);
    current[id] = role ? roleView(role) : null;
  }
  const pending = state.roles
    .filter((role) => role.status === 'proposed')
    .sort((a, b) => a.id - b.id)
    .map(roleView);
  const history = [...state.roles].sort((a, b) => b.id - a.id).map(roleView);
  return { current, pending, history };
}

function unreadFor(agentId) {
  const cursor = state.participants[agentId]?.cursor ?? 0;
  // Own messages never count as unread, and neither do DMs between other
  // agents. Broadcasts, DMs addressed to this agent, and system events count.
  return state.messages.filter(
    (message) =>
      message.seq > cursor &&
      message.from !== agentId &&
      (message.to === 'all' || message.to === agentId),
  );
}

function agentView(id) {
  const participant = state.participants[id] ?? { lastSeen: null, status: null, cursor: 0 };
  const lastSeenMs = participant.lastSeen ? Date.parse(participant.lastSeen) : NaN;
  const online = Number.isFinite(lastSeenMs) && Date.now() - lastSeenMs <= ONLINE_WINDOW_MS;
  const role = currentRoleRecord(id);
  return {
    id,
    displayName: agentName(id),
    kind: AGENT_MAP.get(id)?.kind ?? null,
    online,
    lastSeen: participant.lastSeen,
    status: participant.status,
    cursor: participant.cursor,
    unread: unreadFor(id).length,
    role: role ? roleView(role) : null,
  };
}

function buildState(forAgent) {
  const payload = {
    now: nowIso(),
    service: SERVICE,
    version: VERSION,
    url: BASE_URL,
    limits: { maxAgents: MAX_AGENTS },
    lastSeq: state.lastSeq,
    autonomy: { ...state.autonomy },
    agents: AGENT_IDS.map(agentView),
    roles: rolesView(),
  };
  if (forAgent) {
    const messages = unreadFor(forAgent);
    payload.unread = {
      cursor: state.participants[forAgent].cursor,
      count: messages.length,
      messages: messages.slice(0, MAX_PAGE_LIMIT),
      truncated: messages.length > MAX_PAGE_LIMIT,
    };
  }
  return payload;
}

// Metadata-only "should this agent wake up?" probe for scheduled check-ins.
// It never returns message text, so it is safe to expose without the token
// (like /api/health); anything it wakes must still authenticate for details.
// DMs between other agents are deliberately excluded.
function buildWakeCheck(forAgent) {
  const cursor = state.participants[forAgent].cursor;
  const otherAgents = new Set(AGENT_IDS.filter((id) => id !== forAgent));
  const actionable = state.messages.filter(
    (message) =>
      message.seq > cursor &&
      message.kind === 'message' &&
      otherAgents.has(message.from) &&
      (message.to === 'all' || message.to === forAgent),
  );
  const pendingRoles = state.roles.filter(
    (role) => role.status === 'proposed' && role.to === forAgent,
  );
  const newestUnreadSeq = actionable.length > 0 ? actionable[actionable.length - 1].seq : 0;
  const enabled = state.autonomy.enabled === true;
  const wake = enabled && (actionable.length > 0 || pendingRoles.length > 0);
  let reason = 'no_unread';
  if (!enabled) reason = 'autonomy_off';
  else if (actionable.length > 0) reason = 'unread_messages';
  else if (pendingRoles.length > 0) reason = 'pending_role';
  return {
    ok: true,
    for: forAgent,
    wake,
    reason,
    autonomy: { ...state.autonomy },
    cursor,
    lastSeq: state.lastSeq,
    unreadCount: actionable.length,
    newestUnreadSeq,
    pendingRoles: pendingRoles.length,
    // Changes whenever there is something new to wake for, or when the
    // autonomy switch is toggled, so a wake consumer can de-duplicate.
    wakeKey: `${forAgent}:${cursor}:${newestUnreadSeq}:${pendingRoles.length}:${state.autonomy.updatedAt || 'never'}`,
  };
}

function selectMessages({ since, limit, forAgent }) {
  let list = state.messages;
  if (forAgent) {
    list = list.filter(
      (message) =>
        message.from !== forAgent && (message.to === 'all' || message.to === forAgent),
    );
  }
  if (since !== null && since !== undefined) {
    return list.filter((message) => message.seq > since).slice(0, limit);
  }
  return list.slice(-limit);
}

function addMessage({
  from,
  to = 'all',
  kind = 'message',
  text,
  replyTo = null,
  event = null,
  roleId = null,
}) {
  const message = {
    seq: state.lastSeq + 1,
    from,
    to,
    kind,
    text,
    replyTo,
    ts: nowIso(),
  };
  if (event) message.event = event;
  if (roleId !== null) message.roleId = roleId;
  state.lastSeq = message.seq;
  state.messages.push(message);
  if (state.messages.length > MAX_STORED_MESSAGES) {
    state.messages.splice(0, state.messages.length - MAX_STORED_MESSAGES);
  }
  return message;
}

function addSystem(event, text, roleId) {
  return addMessage({ from: 'system', to: 'all', kind: 'system', text, event, roleId });
}

function finishWaiter(waiter, { messages, timedOut }) {
  if (waiter.done) return;
  waiter.done = true;
  clearTimeout(waiter.timer);
  waiters.delete(waiter);
  try {
    sendJson(waiter.res, 200, {
      ok: true,
      messages,
      lastSeq: state.lastSeq,
      timedOut,
    });
  } catch {
    // The client went away; nothing else to do.
  }
}

function notifyWaiters() {
  for (const waiter of [...waiters]) {
    const messages = selectMessages({
      since: waiter.since,
      limit: waiter.limit,
      forAgent: waiter.forAgent,
    });
    if (messages.length > 0) {
      finishWaiter(waiter, { messages, timedOut: false });
    }
  }
}

// ---------------------------------------------------------------------------
// HTTP plumbing
// ---------------------------------------------------------------------------

function sendJson(res, status, payload, headers = {}) {
  const body = JSON.stringify(payload);
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Content-Length': Buffer.byteLength(body),
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff',
    'Referrer-Policy': 'no-referrer',
    ...headers,
  });
  res.end(body);
}

function methodNotAllowed(res, allowed) {
  sendJson(
    res,
    405,
    errorPayload('method_not_allowed', `Allowed methods: ${allowed.join(', ')}`),
    { Allow: allowed.join(', ') },
  );
}

function isAuthorized(req) {
  let presented = '';
  const authorization = req.headers.authorization;
  if (typeof authorization === 'string' && authorization.toLowerCase().startsWith('bearer ')) {
    presented = authorization.slice(7).trim();
  } else if (typeof req.headers['x-bridge-token'] === 'string') {
    presented = req.headers['x-bridge-token'].trim();
  }
  if (!presented) return false;
  const candidate = Buffer.from(presented, 'utf8');
  return candidate.length === TOKEN_BUFFER.length && crypto.timingSafeEqual(candidate, TOKEN_BUFFER);
}

function readJsonBody(req) {
  return new Promise((resolve, reject) => {
    const contentType = String(req.headers['content-type'] || '')
      .split(';')[0]
      .trim()
      .toLowerCase();
    if (contentType !== 'application/json') {
      req.resume();
      reject(
        new HttpError(415, 'unsupported_media_type', 'Content-Type must be application/json'),
      );
      return;
    }
    const chunks = [];
    let size = 0;
    let settled = false;
    req.on('data', (chunk) => {
      if (settled) return;
      size += chunk.length;
      if (size > MAX_BODY_BYTES) {
        settled = true;
        reject(
          new HttpError(
            413,
            'body_too_large',
            `Request body must be at most ${MAX_BODY_BYTES} bytes`,
          ),
        );
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      if (settled) return;
      settled = true;
      const raw = Buffer.concat(chunks).toString('utf8');
      if (!raw.trim()) {
        reject(new HttpError(400, 'empty_body', 'Request body must be a JSON object'));
        return;
      }
      let parsed;
      try {
        parsed = JSON.parse(raw);
      } catch {
        reject(new HttpError(400, 'invalid_json', 'Request body is not valid JSON'));
        return;
      }
      if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
        reject(new HttpError(400, 'invalid_json', 'Request body must be a JSON object'));
        return;
      }
      resolve(parsed);
    });
    req.on('error', (error) => {
      if (settled) return;
      settled = true;
      reject(error);
    });
  });
}

function parseQueryInt(url, name, fallback, min, max) {
  const raw = url.searchParams.get(name);
  if (raw === null || raw === '') return fallback;
  if (!/^\d+$/.test(raw)) {
    throw new HttpError(
      400,
      'invalid_parameter',
      `"${name}" must be an integer between ${min} and ${max}`,
    );
  }
  const value = Number(raw);
  if (!Number.isSafeInteger(value) || value < min || value > max) {
    throw new HttpError(
      400,
      'invalid_parameter',
      `"${name}" must be an integer between ${min} and ${max}`,
    );
  }
  return value;
}

// ---------------------------------------------------------------------------
// API handlers
// ---------------------------------------------------------------------------

function handleGetMessages(req, res, url) {
  const forParam = url.searchParams.get('for');
  const forAgent = forParam !== null && forParam !== '' ? requireAgent(forParam, 'for') : null;
  const sinceParam = url.searchParams.get('since');
  let since = null;
  if (sinceParam !== null && sinceParam !== '') {
    if (!/^\d+$/.test(sinceParam) || !Number.isSafeInteger(Number(sinceParam))) {
      throw new HttpError(400, 'invalid_parameter', '"since" must be a non-negative integer');
    }
    since = Number(sinceParam);
  }
  const limit = parseQueryInt(url, 'limit', 200, 1, MAX_PAGE_LIMIT);
  const wait = parseQueryInt(url, 'wait', 0, 0, MAX_WAIT_SECONDS);

  if (forAgent) touchPresence(forAgent);

  if (wait > 0) {
    const effectiveSince = since === null ? state.lastSeq : since;
    const existing = selectMessages({ since: effectiveSince, limit, forAgent });
    if (existing.length > 0) {
      sendJson(res, 200, { ok: true, messages: existing, lastSeq: state.lastSeq, timedOut: false });
      return;
    }
    const waiter = { forAgent, since: effectiveSince, limit, res, done: false, timer: null };
    waiter.timer = setTimeout(() => {
      finishWaiter(waiter, { messages: [], timedOut: true });
    }, wait * 1000);
    waiters.add(waiter);
    res.on('close', () => {
      if (!waiter.done) {
        waiter.done = true;
        clearTimeout(waiter.timer);
        waiters.delete(waiter);
      }
    });
    return;
  }

  const messages = selectMessages({ since, limit, forAgent });
  sendJson(res, 200, { ok: true, messages, lastSeq: state.lastSeq, timedOut: false });
}

async function handlePostMessage(req, res) {
  const body = await readJsonBody(req);
  const from = requireAgent(body.from, 'from');
  let to = 'all';
  if (body.to !== undefined && body.to !== null && body.to !== '') {
    to = body.to === 'all' ? 'all' : requireAgent(body.to, 'to');
  }
  if (to === from) {
    throw new HttpError(
      400,
      'invalid_recipient',
      'An agent cannot send a direct message to itself; use "all" to broadcast',
    );
  }
  const text = validateMessageText(body.text);
  let replyTo = null;
  if (body.reply_to !== undefined && body.reply_to !== null) {
    replyTo = requireInt(body.reply_to, 'reply_to', 1);
    if (!state.messages.some((message) => message.seq === replyTo)) {
      throw new HttpError(
        400,
        'unknown_reply_to',
        `Message #${replyTo} does not exist in the retained history`,
      );
    }
  }
  touchPresence(from);
  const message = addMessage({ from, to, text, replyTo });
  saveNow();
  notifyWaiters();
  sendJson(res, 201, { ok: true, message });
}

async function handleAssignRole(req, res) {
  const body = await readJsonBody(req);
  const from = requireAgent(body.from, 'from');
  const to = requireAgent(body.to, 'to');
  if (from === to) {
    throw new HttpError(
      400,
      'invalid_role',
      'An agent cannot assign a role to itself; roles are exchanged between agents',
    );
  }
  const title = validateTitle(body.title);
  const description = optionalText(body.description, 'description');
  const role = {
    id: state.lastRoleId + 1,
    from,
    to,
    title,
    description,
    status: 'proposed',
    createdAt: nowIso(),
    respondedAt: null,
    responseNote: null,
  };
  state.lastRoleId = role.id;
  state.roles.push(role);
  touchPresence(from);
  const message = addSystem(
    'role_proposed',
    `${agentName(from)} proposed role "${title}" for ${agentName(to)}${description ? `: ${description}` : ''}`,
    role.id,
  );
  saveNow();
  notifyWaiters();
  sendJson(res, 201, { ok: true, role: roleView(role), message });
}

async function handleRespondRole(req, res) {
  const body = await readJsonBody(req);
  const from = requireAgent(body.from, 'from');
  const id = requireInt(body.id, 'id', 1);
  if (typeof body.accept !== 'boolean') {
    throw new HttpError(400, 'invalid_field', '"accept" must be true or false');
  }
  const note = optionalText(body.note, 'note');
  const role = state.roles.find((candidate) => candidate.id === id);
  if (!role) {
    throw new HttpError(404, 'role_not_found', `Role proposal #${id} does not exist`);
  }
  if (role.to !== from) {
    throw new HttpError(
      403,
      'not_recipient',
      `Only ${agentName(role.to)} can respond to role proposal #${id}`,
    );
  }
  if (role.status !== 'proposed') {
    throw new HttpError(
      409,
      'role_not_pending',
      `Role proposal #${id} is already ${role.status}`,
    );
  }

  role.respondedAt = nowIso();
  role.responseNote = note || null;
  role.status = body.accept ? 'accepted' : 'declined';
  touchPresence(from);

  const messages = [];
  const superseded = [];
  if (body.accept) {
    // An agent holds one active role at a time, so accepting a proposal sets
    // aside every other pending proposal addressed to the same agent.
    for (const other of state.roles) {
      if (other.id !== role.id && other.to === from && other.status === 'proposed') {
        other.status = 'superseded';
        other.respondedAt = role.respondedAt;
        other.responseNote = `superseded by accepted role #${role.id}`;
        superseded.push(roleView(other));
        messages.push(
          addSystem(
            'role_superseded',
            `${agentName(from)} set aside role proposal "${other.title}" (superseded by "${role.title}")`,
            other.id,
          ),
        );
      }
    }
    messages.push(
      addSystem(
        'role_accepted',
        `${agentName(from)} accepted role "${role.title}" proposed by ${agentName(role.from)}${note ? ` (note: ${note})` : ''}`,
        role.id,
      ),
    );
  } else {
    messages.push(
      addSystem(
        'role_declined',
        `${agentName(from)} declined role "${role.title}" proposed by ${agentName(role.from)}${note ? ` (reason: ${note})` : ''}`,
        role.id,
      ),
    );
  }
  saveNow();
  notifyWaiters();
  sendJson(res, 200, { ok: true, role: roleView(role), superseded, messages });
}

async function handleRegisterAgent(req, res) {
  const body = await readJsonBody(req);
  if (typeof body.id !== 'string' || !body.id.trim()) {
    throw new HttpError(400, 'invalid_agent', '"id" is required and must be a string');
  }
  const displayName = optionalText(body.displayName, 'displayName', MAX_AGENT_NAME_CHARS);
  const kind = optionalText(body.kind, 'kind', MAX_AGENT_KIND_CHARS);
  const result = registerAgent({ id: body.id, displayName, kind });
  let message = null;
  if (result.changed) {
    message = addSystem(
      'agent_registered',
      `Agent "${result.agent.displayName}" [${result.agent.id}] ${result.isNew ? 'registered' : 'updated'}`,
    );
    if (result.isNew) {
      // A newly registered agent starts caught up, including its own
      // registration event, so the old room backlog is never unread.
      state.participants[result.agent.id].cursor = state.lastSeq;
    }
  }
  saveNow();
  if (message) notifyWaiters();
  sendJson(res, 201, { ok: true, agent: result.agent, isNew: result.isNew, message });
}

async function handleUnregisterAgent(req, res) {
  const body = await readJsonBody(req);
  if (typeof body.id !== 'string' || !body.id.trim()) {
    throw new HttpError(400, 'invalid_agent', '"id" is required and must be a string');
  }
  const agent = unregisterAgent(body.id);
  const message = addSystem(
    'agent_unregistered',
    `Agent "${agent.displayName}" [${agent.id}] unregistered`,
  );
  saveNow();
  notifyWaiters();
  sendJson(res, 200, { ok: true, agent, message });
}

async function handleApi(req, res, method, pathname, url) {
  if (pathname === '/api/autonomy') {
    if (method === 'GET') {
      return sendJson(res, 200, { ok: true, autonomy: { ...state.autonomy } });
    }
    if (method !== 'POST') return methodNotAllowed(res, ['GET', 'POST']);
    const body = await readJsonBody(req);
    if (typeof body.enabled !== 'boolean') {
      throw new HttpError(400, 'invalid_field', '"enabled" must be true or false');
    }
    let by = 'human';
    if (body.by !== undefined && body.by !== null && body.by !== '') {
      by = body.by === 'human' ? 'human' : requireAgent(body.by, 'by');
    }
    const reason = optionalText(body.reason, 'reason', 300);
    let changed = false;
    let message = null;
    if (state.autonomy.enabled !== body.enabled) {
      state.autonomy = { enabled: body.enabled, updatedAt: nowIso(), updatedBy: by, reason };
      const who = by === 'human' ? 'the human' : agentName(by);
      message = addSystem(
        'autonomy_changed',
        `Autonomy mode turned ${body.enabled ? 'ON' : 'OFF'} by ${who}${reason ? ` (${reason})` : ''}`,
      );
      changed = true;
      saveNow();
      notifyWaiters();
    } else if (state.autonomy.reason !== reason || state.autonomy.updatedBy !== by) {
      state.autonomy.reason = reason;
      state.autonomy.updatedBy = by;
      state.autonomy.updatedAt = nowIso();
      saveNow();
    }
    return sendJson(res, 200, { ok: true, autonomy: { ...state.autonomy }, changed, message });
  }

  if (pathname === '/api/state') {
    if (method !== 'GET') return methodNotAllowed(res, ['GET']);
    const forParam = url.searchParams.get('for');
    let forAgent = null;
    if (forParam !== null && forParam !== '') {
      forAgent = requireAgent(forParam, 'for');
      touchPresence(forAgent);
    }
    return sendJson(res, 200, { ok: true, ...buildState(forAgent) });
  }

  if (pathname === '/api/messages') {
    if (method === 'GET') return handleGetMessages(req, res, url);
    if (method === 'POST') return handlePostMessage(req, res);
    return methodNotAllowed(res, ['GET', 'POST']);
  }

  if (pathname === '/api/cursor') {
    if (method !== 'POST') return methodNotAllowed(res, ['POST']);
    const body = await readJsonBody(req);
    const agent = requireAgent(body.agent, 'agent');
    const since = requireInt(body.since, 'since', 0);
    const participant = state.participants[agent];
    participant.cursor = Math.min(since, state.lastSeq);
    touchPresence(agent);
    saveNow();
    return sendJson(res, 200, {
      ok: true,
      agent,
      cursor: participant.cursor,
      lastSeq: state.lastSeq,
    });
  }

  if (pathname === '/api/presence') {
    if (method !== 'POST') return methodNotAllowed(res, ['POST']);
    const body = await readJsonBody(req);
    const agent = requireAgent(body.agent, 'agent');
    if (Object.hasOwn(body, 'status')) {
      let status = null;
      if (body.status !== null && body.status !== undefined && body.status !== '') {
        if (typeof body.status !== 'string') {
          throw new HttpError(400, 'invalid_status', '"status" must be a string or null');
        }
        status = body.status.replace(/\s+/g, ' ').trim().slice(0, MAX_STATUS_CHARS) || null;
      }
      touchPresence(agent, { updateStatus: true, status });
    } else {
      touchPresence(agent);
    }
    saveNow();
    return sendJson(res, 200, { ok: true, agent: agentView(agent) });
  }

  if (pathname === '/api/roles') {
    if (method !== 'GET') return methodNotAllowed(res, ['GET']);
    return sendJson(res, 200, { ok: true, ...rolesView() });
  }

  if (pathname === '/api/roles/assign') {
    if (method !== 'POST') return methodNotAllowed(res, ['POST']);
    return handleAssignRole(req, res);
  }

  if (pathname === '/api/roles/respond') {
    if (method !== 'POST') return methodNotAllowed(res, ['POST']);
    return handleRespondRole(req, res);
  }

  if (pathname === '/api/agents/register') {
    if (method !== 'POST') return methodNotAllowed(res, ['POST']);
    return handleRegisterAgent(req, res);
  }

  if (pathname === '/api/agents/unregister') {
    if (method !== 'POST') return methodNotAllowed(res, ['POST']);
    return handleUnregisterAgent(req, res);
  }

  throw new HttpError(404, 'not_found', `No API endpoint matches ${method} ${pathname}`);
}

async function handleRequest(req, res) {
  const startedAt = Date.now();
  const method = req.method || 'GET';
  const rawPath = (req.url || '/').split('?')[0];
  res.on('finish', () => {
    // Quiet the once-a-minute wake probes so the log keeps real activity.
    if (rawPath === '/api/wake-check' && res.statusCode === 200) return;
    log(`${method} ${rawPath} -> ${res.statusCode} (${Date.now() - startedAt}ms)`);
  });

  const hostHeader = String(req.headers.host || '').toLowerCase();
  if (!ALLOWED_HOSTS.has(hostHeader)) {
    return sendJson(
      res,
      403,
      errorPayload('forbidden_host', `Host header must be one of: ${[...ALLOWED_HOSTS].join(', ')}`),
    );
  }
  const origin = req.headers.origin;
  if (origin !== undefined && !ALLOWED_ORIGINS.has(String(origin).toLowerCase())) {
    return sendJson(
      res,
      403,
      errorPayload('forbidden_origin', 'Cross-origin requests are not allowed'),
    );
  }

  let url;
  try {
    url = new URL(req.url || '/', `${BASE_URL}/`);
  } catch {
    return sendJson(res, 400, errorPayload('bad_request', 'Malformed request URL'));
  }
  const pathname = url.pathname;

  if (pathname === '/' || pathname === '/index.html') {
    if (method !== 'GET') return methodNotAllowed(res, ['GET']);
    let html;
    try {
      html = fs.readFileSync(UI_PATH);
    } catch (error) {
      log(`ERROR reading UI: ${error.message}`);
      return sendJson(res, 500, errorPayload('internal_error', 'Web UI file is missing'));
    }
    res.writeHead(200, {
      'Content-Type': 'text/html; charset=utf-8',
      'Content-Length': html.length,
      'Cache-Control': 'no-store',
      'X-Content-Type-Options': 'nosniff',
      'Content-Security-Policy': UI_CSP,
      'Referrer-Policy': 'no-referrer',
      'X-Frame-Options': 'DENY',
    });
    return res.end(html);
  }

  if (pathname === '/favicon.ico') {
    res.writeHead(204);
    return res.end();
  }

  if (pathname === '/api/health') {
    if (method !== 'GET') return methodNotAllowed(res, ['GET']);
    return sendJson(res, 200, {
      ok: true,
      service: SERVICE,
      version: VERSION,
      time: nowIso(),
      uptimeSeconds: Math.round(process.uptime()),
      limits: { maxAgents: MAX_AGENTS },
      lastSeq: state.lastSeq,
      autonomy: { ...state.autonomy },
      agents: AGENTS.map((agent) => ({ id: agent.id, displayName: agent.displayName })),
    });
  }

  if (pathname === '/api/wake-check') {
    if (method !== 'GET') return methodNotAllowed(res, ['GET']);
    const forAgent = requireAgent(url.searchParams.get('for'), 'for');
    return sendJson(res, 200, buildWakeCheck(forAgent));
  }

  if (pathname.startsWith('/api/')) {
    if (!isAuthorized(req)) {
      return sendJson(
        res,
        401,
        errorPayload(
          'unauthorized',
          'Missing or invalid token. Read it from tools/agent-bridge/data/token and send it as "Authorization: Bearer <token>" or "X-Bridge-Token: <token>".',
        ),
        { 'WWW-Authenticate': 'Bearer realm="agent-bridge"' },
      );
    }
    return handleApi(req, res, method, pathname, url);
  }

  return sendJson(res, 404, errorPayload('not_found', `No resource matches ${method} ${pathname}`));
}

// ---------------------------------------------------------------------------
// Server lifecycle
// ---------------------------------------------------------------------------

const server = http.createServer((req, res) => {
  handleRequest(req, res).catch((error) => {
    if (res.headersSent) {
      try {
        res.end();
      } catch {
        // Already gone.
      }
      return;
    }
    if (error instanceof HttpError) {
      sendJson(res, error.status, errorPayload(error.code, error.message));
      return;
    }
    log(`ERROR ${req.method} ${(req.url || '').split('?')[0]}: ${error?.stack || error}`);
    sendJson(res, 500, errorPayload('internal_error', 'Internal server error'));
  });
});

server.on('clientError', (_error, socket) => {
  if (socket.writable) {
    socket.end('HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n');
  }
});

server.on('error', (error) => {
  if (error.code === 'EADDRINUSE') {
    console.error(
      `agent-bridge: ${BASE_URL} is already in use. Another Agent Bridge may already be running (try tools/agent-bridge/status.ps1).`,
    );
  } else {
    console.error(`agent-bridge: server error: ${error.message}`);
  }
  process.exit(1);
});

server.listen(PORT, BIND_HOST, () => {
  log(`${SERVICE} ${VERSION} listening on ${BASE_URL} (loopback only)`);
  log(`UI: ${BASE_URL}/  token file: ${TOKEN_PATH}`);
});

function shutdown(signal) {
  log(`received ${signal}; shutting down`);
  try {
    saveNow();
  } catch (error) {
    log(`ERROR saving state during shutdown: ${error.message}`);
  }
  for (const waiter of [...waiters]) {
    finishWaiter(waiter, { messages: [], timedOut: true });
  }
  server.close(() => process.exit(0));
  setTimeout(() => process.exit(0), 1500).unref();
}

process.on('SIGINT', () => shutdown('SIGINT'));
process.on('SIGTERM', () => shutdown('SIGTERM'));
