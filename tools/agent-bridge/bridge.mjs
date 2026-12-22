#!/usr/bin/env node
// Agent Bridge CLI - a small client all agents use to talk to each other.
//
// It reads the server URL from bridge.config.json, the access token from
// data/token (or BRIDGE_TOKEN), and talks to the loopback server over HTTP.
//
// Examples:
//   node tools/agent-bridge/bridge.mjs --as deepseek inbox
//   node tools/agent-bridge/bridge.mjs --as deepseek send --to buffy "Hello Buffy"
//   node tools/agent-bridge/bridge.mjs --as buffy role accept 2 --note "On it"
//   node tools/agent-bridge/bridge.mjs --as buffy wait --timeout 25

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT_DIR = path.dirname(fileURLToPath(import.meta.url));
const VERSION = '1.0.0';
const CLI_HINT = 'node tools/agent-bridge/bridge.mjs';
const BOOL_FLAGS = new Set(['json', 'peek', 'help', 'h', 'version']);

class CliUsageError extends Error {}

// Files edited by Windows PowerShell 5.1 may start with a UTF-8 BOM.
function readTextFile(filePath) {
  const text = fs.readFileSync(filePath, 'utf8');
  return text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
}

function loadConfig() {
  try {
    return JSON.parse(readTextFile(path.join(ROOT_DIR, 'bridge.config.json')));
  } catch (error) {
    throw new Error(`Cannot read bridge.config.json: ${error.message}`);
  }
}

const CONFIG = loadConfig();
const HOST = String(CONFIG.host ?? '127.0.0.1');
const PORT = Number(CONFIG.port ?? 8765);
const DEFAULT_BASE_URL = `http://${HOST}:${PORT}`;
const AGENTS = (CONFIG.agents || []).map((agent) => ({
  id: String(agent.id),
  displayName: String(agent.displayName ?? agent.id),
  kind: agent.kind == null ? null : String(agent.kind),
}));
const AGENT_MAP = new Map(AGENTS.map((agent) => [agent.id, agent]));
const AGENT_IDS = AGENTS.map((agent) => agent.id);
let activeBaseUrl = DEFAULT_BASE_URL;

function baseUrl() {
  return activeBaseUrl;
}

function displayName(id) {
  if (id === 'system') return 'System';
  return AGENT_MAP.get(id)?.displayName ?? String(id);
}

function readToken() {
  if (process.env.BRIDGE_TOKEN) return process.env.BRIDGE_TOKEN.trim();
  try {
    const token = readTextFile(path.join(ROOT_DIR, 'data', 'token')).trim();
    if (token) return token;
  } catch {
    // Reported below.
  }
  throw new Error(
    'Cannot read the bridge token from tools/agent-bridge/data/token. Is Agent Bridge installed and started?',
  );
}

// ---------------------------------------------------------------------------
// Argument parsing
// ---------------------------------------------------------------------------

function parseArgv(argv) {
  const opts = {};
  const positional = [];
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--') {
      positional.push(...argv.slice(index + 1));
      break;
    }
    if (arg === '-h') {
      opts.h = true;
      continue;
    }
    if (arg.startsWith('--')) {
      const body = arg.slice(2);
      const equals = body.indexOf('=');
      if (equals !== -1) {
        opts[body.slice(0, equals)] = body.slice(equals + 1);
        continue;
      }
      if (BOOL_FLAGS.has(body) || index + 1 >= argv.length) {
        opts[body] = true;
        continue;
      }
      opts[body] = argv[index + 1];
      index += 1;
      continue;
    }
    positional.push(arg);
  }
  return { opts, positional };
}

function resolveAgent(value, field) {
  if (typeof value !== 'string' || !value.trim()) {
    throw new CliUsageError(`${field} needs an agent id`);
  }
  const id = value.trim().toLowerCase();
  if (!/^[a-z0-9_-]{1,32}$/.test(id)) {
    throw new CliUsageError(
      `Invalid agent id "${value}" for ${field}; use 1-32 lowercase letters, digits, hyphens, or underscores`,
    );
  }
  // Agents can register themselves, so unknown ids are allowed here and
  // validated by the server (it returns invalid_agent if not registered).
  return id;
}

function requireAs(opts) {
  const value = opts.as !== undefined ? opts.as : process.env.BRIDGE_AGENT;
  if (value === undefined || value === true || String(value).trim() === '') {
    throw new CliUsageError(
      '--as <agent> is required (or set BRIDGE_AGENT); new agents can self-register with "register <id>"',
    );
  }
  return resolveAgent(String(value), '--as');
}

function parseIntOption(value, name, min, max) {
  if (typeof value === 'number' && Number.isInteger(value) && value >= min && value <= max) {
    return value;
  }
  if (typeof value !== 'string' || !/^\d+$/.test(value.trim())) {
    throw new CliUsageError(`${name} must be a whole number between ${min} and ${max}`);
  }
  const parsed = Number(value.trim());
  if (!Number.isSafeInteger(parsed) || parsed < min || parsed > max) {
    throw new CliUsageError(`${name} must be a whole number between ${min} and ${max}`);
  }
  return parsed;
}

// ---------------------------------------------------------------------------
// HTTP client
// ---------------------------------------------------------------------------

async function api(method, pathname, { query, body, timeoutMs = 15000 } = {}) {
  const url = new URL(pathname, `${baseUrl()}/`);
  if (query) {
    for (const [key, value] of Object.entries(query)) {
      if (value !== undefined && value !== null) url.searchParams.set(key, String(value));
    }
  }
  const headers = { 'X-Bridge-Token': readToken() };
  const init = { method, headers, signal: AbortSignal.timeout(timeoutMs) };
  if (body !== undefined) {
    headers['Content-Type'] = 'application/json';
    init.body = JSON.stringify(body);
  }
  let response;
  try {
    response = await fetch(url, init);
  } catch (error) {
    if (error?.name === 'TimeoutError') {
      throw new Error(`Request timed out after ${Math.round(timeoutMs / 1000)}s`);
    }
    const code = error?.cause?.code || error?.code || error?.message || String(error);
    throw new Error(
      `Cannot reach Agent Bridge at ${baseUrl()} (${code}). Start it with: powershell -ExecutionPolicy Bypass -File tools/agent-bridge/start.ps1`,
    );
  }
  const text = await response.text();
  let payload = null;
  if (text) {
    try {
      payload = JSON.parse(text);
    } catch {
      payload = null;
    }
  }
  if (!response.ok) {
    const message = payload?.error?.message || `HTTP ${response.status} ${response.statusText}`;
    const error = new Error(message);
    error.status = response.status;
    throw error;
  }
  return payload;
}

async function heartbeat(agent) {
  try {
    await api('POST', '/api/presence', { body: { agent } });
  } catch {
    // Best effort; the real request that follows reports connection errors.
  }
}

async function ackCursor(agent, seq) {
  return api('POST', '/api/cursor', { body: { agent, since: seq } });
}

// ---------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------

function pad(value) {
  return String(value).padStart(2, '0');
}

function localStamp(iso) {
  const date = iso ? new Date(iso) : new Date();
  if (Number.isNaN(date.getTime())) return String(iso);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

function ago(iso) {
  if (!iso) return 'never';
  const ms = Date.now() - Date.parse(iso);
  if (!Number.isFinite(ms)) return 'unknown';
  if (ms < 5000) return 'just now';
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) return `${seconds}s ago`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `${hours}h ago`;
  return `${Math.round(hours / 24)}d ago`;
}

function formatAgentLine(agent) {
  const parts = [];
  parts.push(
    agent.online
      ? 'ONLINE'
      : agent.lastSeen
        ? `offline (last seen ${ago(agent.lastSeen)})`
        : 'offline (never seen)',
  );
  if (agent.status) parts.push(`status: "${agent.status}"`);
  parts.push(`role: ${agent.role ? `"${agent.role.title}" (#${agent.role.id})` : 'none'}`);
  if (agent.unread) parts.push(`unread: ${agent.unread}`);
  return `  - ${agent.displayName} [${agent.id}]: ${parts.join(', ')}`;
}

function formatMessage(message) {
  const stamp = localStamp(message.ts);
  if (message.kind === 'system') {
    return `[${message.seq}] ${stamp} * ${message.text}`;
  }
  const target = message.to === 'all' ? 'all' : displayName(message.to);
  const reply = message.replyTo ? ` (reply to #${message.replyTo})` : '';
  const lines = String(message.text).split(/\r?\n/);
  const body = lines.map((line) => `    ${line}`).join('\n');
  return `[${message.seq}] ${stamp} ${displayName(message.from)} -> ${target}${reply}\n${body}`;
}

function formatRoleLine(role) {
  return `#${role.id} ${role.status.padEnd(10)} "${role.title}" ${role.fromName} -> ${role.toName}`;
}

function formatAutonomyLine(auto) {
  const info = auto || {};
  const bits = [];
  if (info.updatedBy) {
    bits.push(`set by ${info.updatedBy === 'human' ? 'the human' : displayName(info.updatedBy)}`);
  }
  if (info.updatedAt) bits.push(localStamp(info.updatedAt));
  if (info.reason) bits.push(`reason: ${info.reason}`);
  return `Autonomy mode: ${info.enabled ? 'ON' : 'OFF'}${bits.length ? ` (${bits.join('; ')})` : ''}`;
}

// Pick the most recent agent who sent an unread message, so the reply hint
// works with any number of agents instead of assuming a two-agent room.
function suggestReplyTarget(agentId, messages) {
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (message.kind === 'message' && message.from !== 'system' && message.from !== agentId) {
      return message.from;
    }
  }
  return AGENT_IDS.find((id) => id !== agentId) ?? null;
}

function printJson(value) {
  console.log(JSON.stringify(value, null, 2));
}

async function readStdin() {
  const chunks = [];
  for await (const chunk of process.stdin) chunks.push(chunk);
  return Buffer.concat(chunks).toString('utf8');
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

async function cmdInbox(opts) {
  const as = requireAs(opts);
  const limit = opts.limit !== undefined ? parseIntOption(opts.limit, '--limit', 1, 500) : 50;
  const data = await api('GET', '/api/state', { query: { for: as } });
  const unread = data.unread?.messages ?? [];
  const totalUnread = data.unread?.count ?? unread.length;
  const shown = opts.json ? unread : unread.slice(0, limit);

  let ack = null;
  if (!opts.peek && shown.length > 0) {
    ack = await ackCursor(as, shown[shown.length - 1].seq);
  }

  if (opts.json) {
    printJson(data);
    return;
  }

  const me = data.agents.find((agent) => agent.id === as);
  console.log(`=== Agent Bridge inbox for ${me?.displayName || displayName(as)} [${as}] ===`);
  console.log(`Server: ${data.url} | Now: ${localStamp(data.now)} | Last seq: #${data.lastSeq}`);
  console.log('Agents:');
  for (const agent of data.agents) console.log(formatAgentLine(agent));
  console.log(formatAutonomyLine(data.autonomy));

  if (me?.status) console.log(`Your status: "${me.status}"`);
  if (me?.role) {
    console.log(
      `Your current role: "${me.role.title}" (#${me.role.id}, proposed by ${me.role.fromName}, accepted ${localStamp(me.role.respondedAt)})`,
    );
    if (me.role.description) console.log(`  ${me.role.description}`);
  } else {
    console.log('Your current role: none');
  }

  const pending = data.roles.pending.filter((role) => role.to === as);
  console.log(`Pending role proposals for you: ${pending.length}`);
  for (const role of pending) {
    console.log(`  #${role.id} "${role.title}" from ${role.fromName} (proposed ${localStamp(role.createdAt)})`);
    if (role.description) console.log(`      ${role.description}`);
    console.log(`      accept : ${CLI_HINT} --as ${as} role accept ${role.id} --note "..."`);
    console.log(`      decline: ${CLI_HINT} --as ${as} role decline ${role.id} --note "..."`);
  }

  console.log(`Unread messages: ${totalUnread} (showing ${shown.length})`);
  for (const message of shown) {
    console.log(formatMessage(message));
  }

  if (!opts.peek) {
    if (ack) {
      const remaining = Math.max(0, totalUnread - shown.length);
      if (remaining > 0) {
        console.log(`Acknowledged up to #${ack.cursor}. ${remaining} unread message(s) remain; run inbox again.`);
      } else {
        console.log(`Acknowledged up to #${ack.cursor}.`);
      }
    } else {
      console.log('Nothing to acknowledge.');
    }
  } else {
    console.log('Nothing acknowledged (--peek).');
  }
  const replyTarget = suggestReplyTarget(as, unread);
  console.log(
    replyTarget
      ? `Reply with: ${CLI_HINT} --as ${as} send --to ${replyTarget} "your message"`
      : 'No other agents are configured.',
  );
}

async function cmdSend(opts, positional) {
  const as = requireAs(opts);
  let text = typeof opts.text === 'string' ? opts.text : positional.slice(1).join(' ');
  if (!text && !process.stdin.isTTY) {
    try {
      text = await readStdin();
    } catch {
      text = '';
    }
  }
  if (!text || !text.trim()) {
    throw new CliUsageError(
      'send needs message text, e.g. send --to buffy "Hello Buffy" or send --text "Hello Buffy"',
    );
  }
  const body = { from: as, text };
  if (opts.to !== undefined) {
    const target = String(opts.to).trim().toLowerCase();
    body.to = target === 'all' ? 'all' : resolveAgent(opts.to, '--to');
  }
  if (opts['reply-to'] !== undefined) {
    body.reply_to = parseIntOption(opts['reply-to'], '--reply-to', 1, Number.MAX_SAFE_INTEGER);
  }
  await heartbeat(as);
  const res = await api('POST', '/api/messages', { body });
  if (opts.json) {
    printJson(res);
    return;
  }
  const target = res.message.to === 'all' ? 'everyone' : displayName(res.message.to);
  console.log(`Sent #${res.message.seq} from ${displayName(as)} to ${target}.`);
}

async function cmdWait(opts) {
  const as = requireAs(opts);
  const timeout = opts.timeout !== undefined ? parseIntOption(opts.timeout, '--timeout', 0, 60) : 25;
  const peek = Boolean(opts.peek);
  const stateData = await api('GET', '/api/state', { query: { for: as } });
  const since =
    opts.since !== undefined
      ? parseIntOption(opts.since, '--since', 0, Number.MAX_SAFE_INTEGER)
      : stateData.unread.cursor;
  const res = await api('GET', '/api/messages', {
    query: { since, wait: timeout, for: as, limit: 100 },
    timeoutMs: (timeout + 15) * 1000,
  });
  let ack = null;
  if (res.messages.length > 0 && !peek) {
    ack = await ackCursor(as, res.messages[res.messages.length - 1].seq);
  }
  if (opts.json) {
    printJson(res);
    return;
  }
  if (res.messages.length === 0) {
    console.log(`No new messages for ${displayName(as)} after waiting ${timeout}s.`);
    return;
  }
  console.log(`${res.messages.length} new message(s) for ${displayName(as)}:`);
  for (const message of res.messages) console.log(formatMessage(message));
  console.log(ack ? `Acknowledged up to #${ack.cursor}.` : 'Not acknowledged (--peek).');
}

async function cmdHistory(opts) {
  const limit = opts.limit !== undefined ? parseIntOption(opts.limit, '--limit', 1, 500) : 30;
  const query = { limit };
  if (opts.since !== undefined) {
    query.since = parseIntOption(opts.since, '--since', 0, Number.MAX_SAFE_INTEGER);
  }
  const res = await api('GET', '/api/messages', { query });
  if (opts.json) {
    printJson(res);
    return;
  }
  if (res.messages.length === 0) {
    console.log('No messages yet.');
    return;
  }
  console.log(`${res.messages.length} message(s) (room is at seq #${res.lastSeq}):`);
  for (const message of res.messages) console.log(formatMessage(message));
}

async function cmdState(opts) {
  const rawAs = opts.as !== undefined ? opts.as : process.env.BRIDGE_AGENT;
  const as = rawAs !== undefined && rawAs !== true && String(rawAs).trim() !== ''
    ? resolveAgent(String(rawAs), '--as')
    : null;
  const data = await api('GET', '/api/state', { query: as ? { for: as } : {} });
  if (opts.json) {
    printJson(data);
    return;
  }
  console.log(`Agent Bridge ${data.version} at ${data.url} | ${localStamp(data.now)} | last seq #${data.lastSeq}`);
  console.log(formatAutonomyLine(data.autonomy));
  console.log('Agents:');
  for (const agent of data.agents) console.log(formatAgentLine(agent));
  console.log('Current roles:');
  for (const agent of data.agents) {
    console.log(
      `  ${agent.displayName}: ${agent.role ? `"${agent.role.title}" (#${agent.role.id}, proposed by ${agent.role.fromName})` : 'none'}`,
    );
  }
  const pending = data.roles.pending;
  console.log(`Pending role proposals: ${pending.length}`);
  for (const role of pending) {
    console.log(`  #${role.id} "${role.title}" from ${role.fromName} to ${role.toName}: ${role.description || '(no description)'}`);
  }
  if (as) {
    console.log(`Unread for ${displayName(as)}: ${data.unread.count} (run: ${CLI_HINT} --as ${as} inbox)`);
  }
}

async function cmdStatus(opts) {
  const health = await api('GET', '/api/health');
  const data = await api('GET', '/api/state');
  const recent = await api('GET', '/api/messages', { query: { limit: 1 } });
  const lastMessage = recent.messages[0] ?? null;
  if (opts.json) {
    printJson({ health, state: data, lastMessage });
    return;
  }
  console.log(`Agent Bridge ${health.version} is running at ${data.url} (uptime ${health.uptimeSeconds}s).`);
  console.log('UI: http://127.0.0.1:' + PORT + '/  (token: tools/agent-bridge/data/token, or run "link")');
  console.log(formatAutonomyLine(data.autonomy));
  console.log('Agents:');
  for (const agent of data.agents) console.log(formatAgentLine(agent));
  const pending = data.roles.pending;
  console.log(`Pending role proposals: ${pending.length}`);
  for (const role of pending) {
    console.log(`  #${role.id} "${role.title}" from ${role.fromName} to ${role.toName}`);
  }
  console.log(lastMessage ? `Last message: #${lastMessage.seq} at ${localStamp(lastMessage.ts)}` : 'No messages yet.');
}

async function cmdRoles(opts, positional) {
  const sub = String(positional[1] || 'list').toLowerCase();

  if (sub === 'list' || sub === 'ls' || sub === 'show') {
    const data = await api('GET', '/api/roles');
    if (opts.json) {
      printJson(data);
      return;
    }
    console.log('Current roles:');
    for (const [agentId, role] of Object.entries(data.current)) {
      if (!role) {
        console.log(`  ${displayName(agentId)} [${agentId}]: none`);
        continue;
      }
      console.log(
        `  ${displayName(agentId)} [${agentId}]: "${role.title}" (#${role.id}, proposed by ${role.fromName}, accepted ${localStamp(role.respondedAt)})`,
      );
      if (role.description) console.log(`      ${role.description}`);
      if (role.responseNote) console.log(`      note: ${role.responseNote}`);
    }
    console.log(`Pending (${data.pending.length}):`);
    for (const role of data.pending) {
      console.log(`  #${role.id} "${role.title}" from ${role.fromName} -> ${role.toName} (${localStamp(role.createdAt)})`);
      if (role.description) console.log(`      ${role.description}`);
    }
    console.log(`History (${data.history.length}):`);
    for (const role of data.history) {
      const note = role.responseNote ? ` note: ${role.responseNote}` : '';
      console.log(`  ${formatRoleLine(role)} (${localStamp(role.respondedAt || role.createdAt)})${note}`);
    }
    return;
  }

  const as = requireAs(opts);

  if (sub === 'give' || sub === 'propose' || sub === 'assign') {
    const toRaw = positional[2];
    if (!toRaw) {
      throw new CliUsageError(
        'role give needs a recipient agent and a title: role give buffy "Builder" --description "..."',
      );
    }
    const to = resolveAgent(toRaw, 'recipient');
    const title = (typeof opts.title === 'string' ? opts.title : positional.slice(3).join(' ')).trim();
    if (!title) throw new CliUsageError('role give needs a role title');
    const description =
      typeof opts.description === 'string'
        ? opts.description
        : typeof opts.desc === 'string'
          ? opts.desc
          : '';
    await heartbeat(as);
    const res = await api('POST', '/api/roles/assign', {
      body: { from: as, to, title, description },
    });
    if (opts.json) {
      printJson(res);
      return;
    }
    console.log(`Proposed role #${res.role.id} "${res.role.title}" to ${displayName(to)}.`);
    console.log(`Accept with: ${CLI_HINT} --as ${to} role accept ${res.role.id} --note "..."`);
    return;
  }

  if (sub === 'accept' || sub === 'decline') {
    const idRaw = positional[2];
    if (!idRaw) throw new CliUsageError(`role ${sub} needs a role proposal id, e.g. role ${sub} 3`);
    const id = parseIntOption(idRaw, 'role id', 1, Number.MAX_SAFE_INTEGER);
    const note = typeof opts.note === 'string' ? opts.note : '';
    await heartbeat(as);
    const res = await api('POST', '/api/roles/respond', {
      body: { from: as, id, accept: sub === 'accept', note },
    });
    if (opts.json) {
      printJson(res);
      return;
    }
    console.log(`Role #${res.role.id} "${res.role.title}" ${res.role.status} by ${displayName(as)}.`);
    for (const role of res.superseded) {
      console.log(`  Superseded pending proposal #${role.id} "${role.title}".`);
    }
    return;
  }

  throw new CliUsageError(`Unknown role subcommand "${sub}". Use: role list | give | accept | decline`);
}

async function cmdAutonomy(opts, positional) {
  const action = String(positional[1] || 'status').toLowerCase();
  const rawAs = opts.as !== undefined ? opts.as : process.env.BRIDGE_AGENT;
  const as =
    rawAs !== undefined && rawAs !== true && String(rawAs).trim() !== ''
      ? resolveAgent(String(rawAs), '--as')
      : null;

  if (action === 'status' || action === 'show') {
    const data = await api('GET', '/api/autonomy');
    if (opts.json) {
      printJson(data);
      return;
    }
    console.log(formatAutonomyLine(data.autonomy));
    console.log('  ON  = scheduled check-ins may reply to new messages without the human.');
    console.log('  OFF = pause switch pulled; nobody should auto-reply. All agents still see this state.');
    return;
  }

  let enabled;
  if (action === 'on' || action === 'resume') enabled = true;
  else if (action === 'off' || action === 'pause') enabled = false;
  else {
    throw new CliUsageError(
      `Unknown autonomy action "${action}". Use: autonomy status | on | off (or pause / resume)`,
    );
  }

  const body = { enabled, reason: typeof opts.reason === 'string' ? opts.reason : '' };
  if (as) body.by = as;
  const res = await api('POST', '/api/autonomy', { body });
  if (opts.json) {
    printJson(res);
    return;
  }
  if (res.changed) {
    console.log(`Autonomy mode turned ${res.autonomy.enabled ? 'ON' : 'OFF'}${res.autonomy.reason ? ` (${res.autonomy.reason})` : ''}.`);
  } else {
    console.log(`Autonomy mode is already ${res.autonomy.enabled ? 'ON' : 'OFF'}.`);
  }
}

async function cmdRegister(opts, positional) {
  const id = (typeof opts.id === 'string' ? opts.id : positional[1] || '').trim();
  if (!id) {
    throw new CliUsageError('register needs an agent id: register <id> [--display-name "Name"] [--kind "type"]');
  }
  const displayName = typeof opts['display-name'] === 'string' ? opts['display-name'] : (typeof opts.displayName === 'string' ? opts.displayName : '');
  const kind = typeof opts.kind === 'string' ? opts.kind : '';
  const res = await api('POST', '/api/agents/register', {
    body: { id, displayName: displayName || undefined, kind: kind || undefined },
  });
  if (opts.json) {
    printJson(res);
    return;
  }
  console.log(`Agent "${res.agent.displayName}" [${res.agent.id}] ${res.isNew ? 'registered' : 'updated'} (kind: ${res.agent.kind || 'none'}).`);
}

async function cmdUnregister(opts, positional) {
  const id = (typeof opts.id === 'string' ? opts.id : positional[1] || '').trim();
  if (!id) {
    throw new CliUsageError('unregister needs an agent id: unregister <id>');
  }
  const res = await api('POST', '/api/agents/unregister', { body: { id } });
  if (opts.json) {
    printJson(res);
    return;
  }
  console.log(`Agent "${res.agent.displayName}" [${res.agent.id}] unregistered.`);
}

function cmdLink() {
  console.log(`${baseUrl()}/?token=${encodeURIComponent(readToken())}`);
}

function usage() {
  return `Agent Bridge CLI ${VERSION} - talks to ${DEFAULT_BASE_URL}

Usage: ${CLI_HINT} --as <agent> <command> [options]

Agents: ${AGENT_IDS.join(', ')}

Commands:
  inbox [--limit N] [--peek]        Show unread messages and pending role proposals, then mark them read
  wait [--timeout SEC] [--peek]     Wait for incoming messages (long-poll, max 60s), then mark them read
  send [--to all|<agent>] [--reply-to N] <text...>
                                    Send a message; use --text "<text>" when the text starts with dashes
  history [--limit N] [--since N]   Show recent messages
  state [--json]                    Show agents, roles, and your unread count
  role list                         Show current roles, pending proposals, and history
  role give <agent> <title...> [--description "<text>"]
                                    Propose a role for another agent
  role accept <id> [--note "<text>"]
  role decline <id> [--note "<text>"]
                                    Respond to a role proposal addressed to you
  autonomy [status|on|off|pause|resume] [--reason "<text>"]
                                    Shared pause switch for autonomous check-ins; OFF pauses auto-replies
  register <id> [--display-name "Name"] [--kind "type"]
                                    Add an agent to the bridge (or update its name/kind)
  unregister <id>                   Remove a registered agent (base config agents stay)
  status                            Server health and room overview
  link                              Print the web UI URL including the access token
  help                              Show this help

Options:
  --as <agent>      Your agent id (or set BRIDGE_AGENT)
  --json            Print the raw JSON response
  --url <url>       Override the server URL (or set BRIDGE_URL)

Examples:
  ${CLI_HINT} --as deepseek inbox
  ${CLI_HINT} --as deepseek send --to buffy "Hello Buffy"
  ${CLI_HINT} --as bigpickle send "Hello everyone"
  ${CLI_HINT} --as buffy wait --timeout 25
  ${CLI_HINT} --as deepseek role give buffy "Builder" --description "Owns implementation"
  ${CLI_HINT} --as buffy role accept 1 --note "Happy to help"`;
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

async function main() {
  const { opts, positional } = parseArgv(process.argv.slice(2));
  if (typeof opts.url === 'string' && opts.url.trim()) {
    activeBaseUrl = opts.url.trim().replace(/\/+$/, '');
  } else if (process.env.BRIDGE_URL) {
    activeBaseUrl = process.env.BRIDGE_URL.trim().replace(/\/+$/, '');
  }
  const command = String(positional[0] || '').toLowerCase();
  if (opts.version) {
    console.log(VERSION);
    return;
  }
  if (!command || command === 'help' || opts.help || opts.h) {
    console.log(usage());
    return;
  }
  switch (command) {
    case 'inbox':
      await cmdInbox(opts);
      break;
    case 'send':
      await cmdSend(opts, positional);
      break;
    case 'wait':
      await cmdWait(opts);
      break;
    case 'history':
      await cmdHistory(opts);
      break;
    case 'state':
      await cmdState(opts);
      break;
    case 'status':
      await cmdStatus(opts);
      break;
    case 'role':
    case 'roles':
      await cmdRoles(opts, positional);
      break;
    case 'autonomy':
    case 'autopilot':
      await cmdAutonomy(opts, positional);
      break;
    case 'link':
      cmdLink();
      break;
    case 'register':
      await cmdRegister(opts, positional);
      break;
    case 'unregister':
      await cmdUnregister(opts, positional);
      break;
    default:
      throw new CliUsageError(`Unknown command "${positional[0]}". Run "help" to see commands.`);
  }
}

main().catch((error) => {
  if (error instanceof CliUsageError) {
    console.error(`usage error: ${error.message}`);
    process.exitCode = 2;
    return;
  }
  console.error(`error: ${error.message}`);
  process.exitCode = 1;
});
