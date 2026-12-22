#!/usr/bin/env node
// Multi-agent integration test for Agent Bridge (2 -> 3 -> 5 -> 15 agents).
// Copies the bridge into a temp directory, runs it on an ephemeral loopback port,
// and never touches tools/agent-bridge/data or the live server.
//
// Run from the project root:
//   node tools/agent-bridge/test-multi-agent.mjs
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const SOURCE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = fs.mkdtempSync(path.join(os.tmpdir(), 'agent-bridge-multi-'));
const DATA = path.join(ROOT, 'data');
const CONFIG = path.join(ROOT, 'bridge.config.json');

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

function copyBridge() {
  fs.mkdirSync(path.join(ROOT, 'public'), { recursive: true });
  for (const file of ['server.mjs', 'bridge.mjs']) {
    fs.copyFileSync(path.join(SOURCE, file), path.join(ROOT, file));
  }
  fs.copyFileSync(
    path.join(SOURCE, 'public', 'index.html'),
    path.join(ROOT, 'public', 'index.html'),
  );
}

function writeConfig(agents, port) {
  fs.writeFileSync(
    CONFIG,
    `${JSON.stringify({ service: 'agent-bridge', host: '127.0.0.1', port, agents }, null, 2)}\n`,
    'utf8',
  );
}

const TWO = [
  { id: 'deepseek', displayName: 'DeepSeek', kind: 'opencode' },
  { id: 'buffy', displayName: 'Buffy', kind: 'freebuff' },
];
const THREE = [
  ...TWO,
  { id: 'bigpickle', displayName: 'Big Pickle', kind: 'opencode' },
];
const FIVE = [
  ...THREE,
  { id: 'nova', displayName: 'Nova', kind: 'opencode' },
  { id: 'orion', displayName: 'Orion', kind: 'opencode' },
];
const EXTRA_TEN = Array.from({ length: 10 }, (_, index) => {
  const number = String(index + 1).padStart(2, '0');
  return { id: `agent${number}`, displayName: `Agent ${number}`, kind: 'opencode' };
});
const FIFTEEN = [...FIVE, ...EXTRA_TEN];
const GUESTS = Array.from({ length: 10 }, (_, index) => ({
  id: `guest${index + 1}`,
  displayName: `Guest ${index + 1}`,
  kind: 'openai',
}));

let child = null;
let base = '';
let token = '';

async function startServer() {
  child = spawn(process.execPath, ['server.mjs'], {
    cwd: ROOT,
    stdio: ['ignore', 'ignore', 'pipe'],
    windowsHide: true,
  });
  let stderr = '';
  child.stderr.on('data', (chunk) => {
    stderr += chunk.toString();
  });
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const res = await fetch(`${base}/api/health`);
      const body = await res.text();
      if (res.ok && body.includes('"ok":true')) {
        token = fs.readFileSync(path.join(DATA, 'token'), 'utf8').trim();
        return;
      }
    } catch {
      // not listening yet
    }
    if (child.exitCode !== null) break;
    await sleep(100);
  }
  throw new Error(`server did not start: ${stderr}`);
}

async function stopServer() {
  if (!child || child.exitCode !== null) return;
  const exited = new Promise((resolve) => child.once('exit', resolve));
  child.kill();
  const winner = await Promise.race([exited, sleep(3000).then(() => 'timeout')]);
  if (winner === 'timeout') {
    spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' });
    await sleep(300);
  }
  child = null;
}

async function apiRaw(method, pathname, body, useToken = true) {
  const headers = { accept: 'application/json' };
  if (useToken) headers['X-Bridge-Token'] = token;
  if (body !== undefined) headers['Content-Type'] = 'application/json';
  const res = await fetch(`${base}${pathname}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  let payload;
  try {
    payload = JSON.parse(text);
  } catch {
    payload = text;
  }
  return { status: res.status, payload };
}

async function api(method, pathname, body, useToken = true) {
  const { status, payload } = await apiRaw(method, pathname, body, useToken);
  if (status < 200 || status >= 300) {
    const detail = typeof payload === 'string' ? payload : JSON.stringify(payload);
    throw new Error(`${method} ${pathname} -> ${status}: ${detail}`);
  }
  return payload;
}

function cliResult(args) {
  return spawnSync(process.execPath, ['bridge.mjs', ...args], {
    cwd: ROOT,
    encoding: 'utf8',
    windowsHide: true,
  });
}

function cli(args) {
  const result = cliResult(args);
  assert.equal(result.status, 0, `CLI failed: ${args.join(' ')}\n${result.stderr}`);
  return result.stdout;
}

async function unread(agent) {
  const state = await api('GET', `/api/state?for=${agent}`);
  return state.unread;
}

async function visibleMessages(agent, since) {
  const res = await api('GET', `/api/messages?for=${agent}&since=${since}&limit=100`);
  return res.messages;
}

let totalChecks = 0;
let failedChecks = 0;
async function check(name, fn) {
  totalChecks += 1;
  try {
    await fn();
    console.log(`PASS ${name}`);
  } catch (error) {
    failedChecks += 1;
    console.error(`FAIL ${name}\n${error.stack || error}`);
  }
}

try {
  copyBridge();
  const port = await freePort();
  base = `http://127.0.0.1:${port}`;
  writeConfig(TWO, port);
  await startServer();

  await check('health lists two agents before migration', async () => {
    const health = await api('GET', '/api/health', undefined, false);
    assert.deepEqual(
      health.agents.map((agent) => agent.id),
      ['deepseek', 'buffy'],
    );
    assert.equal(health.limits.maxAgents, 15);
  });

  await check('two-agent room sends DMs and a broadcast', async () => {
    const one = await api('POST', '/api/messages', {
      from: 'deepseek',
      to: 'buffy',
      text: 'dm one',
    });
    const two = await api('POST', '/api/messages', { from: 'buffy', text: 'broadcast two' });
    const three = await api('POST', '/api/messages', {
      from: 'buffy',
      to: 'deepseek',
      text: 'dm three',
    });
    assert.deepEqual([one.message.seq, two.message.seq, three.message.seq], [1, 2, 3]);
  });

  await check('pre-migration unread counts', async () => {
    assert.equal((await unread('deepseek')).count, 2); // broadcast + DM to deepseek
    assert.equal((await unread('buffy')).count, 1); // DM from deepseek
  });

  await stopServer();

  writeConfig(THREE, port);
  await startServer();

  await check('health lists three agents after migration', async () => {
    const health = await api('GET', '/api/health', undefined, false);
    assert.deepEqual(
      health.agents.map((agent) => agent.id),
      ['deepseek', 'buffy', 'bigpickle'],
    );
    assert.equal(health.limits.maxAgents, 15);
  });

  await check('new agent starts caught up, not with the old backlog', async () => {
    const state = await api('GET', '/api/state?for=bigpickle');
    assert.equal(state.lastSeq, 3);
    assert.equal(state.unread.cursor, 3);
    assert.equal(state.unread.count, 0);
    assert.deepEqual(state.unread.messages, []);
    assert.deepEqual(
      state.agents.map((agent) => agent.id),
      ['deepseek', 'buffy', 'bigpickle'],
    );
  });

  await check('existing cursors survive adding an agent', async () => {
    const state = await api('GET', '/api/state?for=deepseek');
    assert.equal(state.unread.cursor, 0);
    assert.equal(state.unread.count, 2);
  });

  await check('three-agent traffic is routed and private', async () => {
    await api('POST', '/api/messages', { from: 'bigpickle', text: 'hello from pickle' }); // #4 all
    await api('POST', '/api/messages', {
      from: 'bigpickle',
      to: 'buffy',
      text: 'pickle to buffy',
    }); // #5
    await api('POST', '/api/messages', {
      from: 'deepseek',
      to: 'buffy',
      text: 'deepseek to buffy',
    }); // #6
    await api('POST', '/api/messages', {
      from: 'buffy',
      to: 'bigpickle',
      text: 'buffy to pickle',
    }); // #7

    const deep = await unread('deepseek');
    const buffy = await unread('buffy');
    const pickle = await unread('bigpickle');
    assert.equal(deep.count, 3, 'deepseek sees #2, #3, #4 only');
    assert.equal(buffy.count, 4, 'buffy sees #1, #4, #5, #6');
    assert.equal(pickle.count, 1, 'bigpickle sees only #7');

    assert.deepEqual(
      (await visibleMessages('bigpickle', 3)).map((message) => message.seq),
      [7],
      'bigpickle must not see DMs between deepseek and buffy',
    );
    assert.deepEqual(
      (await visibleMessages('deepseek', 3)).map((message) => message.seq),
      [4],
      'deepseek must not see DMs to buffy or bigpickle',
    );
  });

  await check("wake-check excludes other agents' DMs", async () => {
    const deep = await api('GET', '/api/wake-check?for=deepseek', undefined, false);
    const buffy = await api('GET', '/api/wake-check?for=buffy', undefined, false);
    const pickle = await api('GET', '/api/wake-check?for=bigpickle', undefined, false);
    assert.equal(deep.unreadCount, 3); // #2, #3, #4
    assert.equal(buffy.unreadCount, 4); // #1, #4, #5, #6
    assert.equal(pickle.unreadCount, 1); // #7 only
    assert.equal(deep.wake, false);
    assert.equal(deep.reason, 'autonomy_off');
  });

  await check('autonomy turns wake-check on for actionable work', async () => {
    await api('POST', '/api/autonomy', {
      enabled: true,
      by: 'human',
      reason: 'multi-agent test',
    });
    const pickle = await api('GET', '/api/wake-check?for=bigpickle', undefined, false);
    assert.equal(pickle.wake, true);
    assert.equal(pickle.reason, 'unread_messages');
    assert.equal(pickle.unreadCount, 1); // #7 only; system events never wake
    assert.match(pickle.wakeKey, /^bigpickle:/);
  });

  await check('CLI inbox is multi-agent and replies to the newest sender', async () => {
    const pickleInbox = cli(['--as', 'bigpickle', 'inbox', '--peek']);
    assert.match(pickleInbox, /Big Pickle \[bigpickle\]/);
    assert.match(pickleInbox, /Unread messages: 2/);
    assert.match(pickleInbox, /--to buffy "your message"/);

    const deepInbox = cli(['--as', 'deepseek', 'inbox', '--peek']);
    assert.match(deepInbox, /Big Pickle \[bigpickle\]/);
    assert.match(deepInbox, /Unread messages: 4/);
    assert.match(deepInbox, /--to bigpickle "your message"/);
  });

  await check('CLI autonomy status uses all-agent wording', async () => {
    const out = cli(['autonomy', 'status']);
    assert.match(out, /All agents still see this state\./);
    assert.doesNotMatch(out, /Both agents/);
  });

  await check('CLI can send as the new agent', async () => {
    const out = cli(['--as', 'bigpickle', 'send', '--to', 'deepseek', '--text', 'CLI to deepseek']);
    assert.match(out, /Sent #9 from Big Pickle to DeepSeek/);
    const state = await api('GET', '/api/state?for=deepseek');
    assert.equal(state.unread.count, 5);
  });

  await check('roles work across three agents', async () => {
    const proposed = await api('POST', '/api/roles/assign', {
      from: 'bigpickle',
      to: 'buffy',
      title: 'Builder (test)',
      description: 'temporary role for the multi-agent test',
    });
    assert.equal(proposed.role.to, 'buffy');
    const buffyWake = await api('GET', '/api/wake-check?for=buffy', undefined, false);
    assert.equal(buffyWake.pendingRoles, 1);
    const deepWake = await api('GET', '/api/wake-check?for=deepseek', undefined, false);
    assert.equal(deepWake.pendingRoles, 0);

    const accepted = await api('POST', '/api/roles/respond', {
      from: 'buffy',
      id: proposed.role.id,
      accept: true,
      note: 'ok',
    });
    assert.equal(accepted.role.status, 'accepted');
    const roles = await api('GET', '/api/roles');
    assert.equal(roles.current.buffy.title, 'Builder (test)');
    assert.equal(roles.current.bigpickle, null);
  });

  await check('cursor ack stops unread for one agent only', async () => {
    const before = await unread('bigpickle');
    assert.ok(before.count >= 1);
    const last = (await api('GET', '/api/messages?limit=1')).messages[0];
    await api('POST', '/api/cursor', { agent: 'bigpickle', since: last.seq });
    assert.equal((await unread('bigpickle')).count, 0);
    assert.ok((await unread('deepseek')).count >= 1);
  });

  // ------------------------------------------------------------------ 5 agents
  await stopServer();
  writeConfig(FIVE, port);
  await startServer();

  await check('health lists five agents and reports the 15-agent limit', async () => {
    const health = await api('GET', '/api/health', undefined, false);
    assert.deepEqual(
      health.agents.map((agent) => agent.id),
      ['deepseek', 'buffy', 'bigpickle', 'nova', 'orion'],
    );
    assert.equal(health.limits.maxAgents, 15);
    const state = await api('GET', '/api/state');
    assert.equal(state.limits.maxAgents, 15);
  });

  await check('new agents start caught up and existing cursors survive 3 -> 5', async () => {
    for (const id of ['nova', 'orion']) {
      const state = await api('GET', `/api/state?for=${id}`);
      assert.equal(state.lastSeq, 11);
      assert.equal(state.unread.cursor, 11, `${id} cursor`);
      assert.equal(state.unread.count, 0, `${id} unread`);
      assert.deepEqual(state.unread.messages, []);
    }
    const deep = await api('GET', '/api/state?for=deepseek');
    assert.equal(deep.unread.cursor, 0);
    assert.equal(deep.unread.count, 7);
    const buffy = await api('GET', '/api/state?for=buffy');
    assert.equal(buffy.unread.cursor, 0);
    assert.equal(buffy.unread.count, 7);
    const pickle = await api('GET', '/api/state?for=bigpickle');
    assert.equal(pickle.unread.cursor, 11);
    assert.equal(pickle.unread.count, 0);
  });

  await check('five-agent traffic is routed and private', async () => {
    await api('POST', '/api/messages', { from: 'nova', text: 'nova broadcast' }); // #12
    await api('POST', '/api/messages', { from: 'orion', to: 'nova', text: 'orion to nova' }); // #13
    await api('POST', '/api/messages', {
      from: 'deepseek',
      to: 'orion',
      text: 'deepseek to orion',
    }); // #14
    await api('POST', '/api/messages', {
      from: 'bigpickle',
      to: 'buffy',
      text: 'pickle to buffy',
    }); // #15
    await api('POST', '/api/messages', {
      from: 'buffy',
      to: 'bigpickle',
      text: 'buffy to pickle',
    }); // #16
    await api('POST', '/api/messages', { from: 'orion', text: 'orion broadcast' }); // #17

    assert.equal((await unread('deepseek')).count, 9);
    assert.equal((await unread('buffy')).count, 10);
    assert.equal((await unread('bigpickle')).count, 3);
    assert.equal((await unread('nova')).count, 2);
    assert.equal((await unread('orion')).count, 2);

    assert.deepEqual((await visibleMessages('nova', 11)).map((m) => m.seq), [13, 17]);
    assert.deepEqual((await visibleMessages('orion', 11)).map((m) => m.seq), [12, 14]);
    assert.deepEqual((await visibleMessages('deepseek', 11)).map((m) => m.seq), [12, 17]);
    assert.deepEqual((await visibleMessages('bigpickle', 11)).map((m) => m.seq), [12, 16, 17]);
    assert.deepEqual((await visibleMessages('buffy', 11)).map((m) => m.seq), [12, 15, 17]);
  });

  await check('wake-check isolates unread work across five agents', async () => {
    const expected = {
      deepseek: 6, // #2, #3, #4, #9, #12, #17
      buffy: 7, // #1, #4, #5, #6, #12, #15, #17
      bigpickle: 3, // #12, #16, #17
      nova: 2, // #13, #17 (own #12 is excluded)
      orion: 2, // #12, #14 (own #17 is excluded)
    };
    for (const [id, count] of Object.entries(expected)) {
      const wake = await api('GET', `/api/wake-check?for=${id}`, undefined, false);
      assert.equal(wake.unreadCount, count, `${id} wake unreadCount`);
      assert.equal(wake.wake, true, `${id} wake`);
      assert.equal(wake.reason, 'unread_messages', `${id} reason`);
      assert.match(wake.wakeKey, new RegExp(`^${id}:`));
    }
  });

  await check('long-poll privacy ignores own broadcasts and other agents DMs', async () => {
    const controller = new AbortController();
    let settled = false;
    const waiting = fetch(`${base}/api/messages?for=nova&since=17&wait=5`, {
      headers: { accept: 'application/json', 'X-Bridge-Token': token },
      signal: controller.signal,
    }).then((res) => res.json());
    waiting.then(
      () => {
        settled = true;
      },
      () => {},
    );
    try {
      await sleep(150);
      await api('POST', '/api/messages', { from: 'nova', text: 'nova own broadcast' }); // #18
      await api('POST', '/api/messages', {
        from: 'orion',
        to: 'deepseek',
        text: 'private orion deepseek',
      }); // #19
      await sleep(400);
      assert.equal(
        settled,
        false,
        'self broadcast and a DM between other agents must not resolve nova wait',
      );
      await api('POST', '/api/messages', {
        from: 'bigpickle',
        to: 'nova',
        text: 'bigpickle to nova',
      }); // #20
      const result = await Promise.race([
        waiting,
        sleep(2000).then(() => {
          throw new Error('long-poll did not resolve for a DM addressed to nova');
        }),
      ]);
      assert.equal(result.timedOut, false);
      assert.deepEqual(result.messages.map((m) => m.seq), [20]);
    } finally {
      controller.abort();
    }
  });

  await check('CLI inbox routes replies across five agents', async () => {
    const novaInbox = cli(['--as', 'nova', 'inbox', '--peek']);
    assert.match(novaInbox, /Nova \[nova\]/);
    assert.match(novaInbox, /Orion \[orion\]/);
    assert.match(novaInbox, /Unread messages: 3/);
    assert.match(novaInbox, /--to bigpickle "your message"/);

    const deepInbox = cli(['--as', 'deepseek', 'inbox', '--peek']);
    assert.match(deepInbox, /Unread messages: 11/);
    assert.match(deepInbox, /--to orion "your message"/);
  });

  await check('CLI can send between new agents', async () => {
    const out = cli(['--as', 'nova', 'send', '--to', 'orion', '--text', 'CLI nova to orion']);
    assert.match(out, /Sent #21 from Nova to Orion/);
    assert.equal((await unread('orion')).count, 4);
  });

  await check('runtime registration reaches 15 and new agents start caught up', async () => {
    for (let index = 0; index < 9; index += 1) {
      const guest = GUESTS[index];
      const res = await api('POST', '/api/agents/register', guest);
      assert.equal(res.isNew, true);
      const state = await api('GET', `/api/state?for=${guest.id}`);
      assert.equal(state.unread.count, 0, `${guest.id} starts with no unread system events`);
      assert.equal(state.unread.cursor, state.lastSeq, `${guest.id} starts caught up`);
    }
    const cliOut = cli([
      'register',
      'guest10',
      '--display-name',
      'Guest 10',
      '--kind',
      'openai',
    ]);
    assert.match(cliOut, /Agent "Guest 10" \[guest10\] registered/);
    const lastState = await api('GET', '/api/state?for=guest10');
    assert.equal(lastState.unread.count, 0);
    assert.equal(lastState.unread.cursor, lastState.lastSeq);

    const health = await api('GET', '/api/health', undefined, false);
    assert.equal(health.agents.length, 15);
    assert.equal(health.limits.maxAgents, 15);
    assert.ok(health.agents.some((agent) => agent.id === 'guest1'));
    assert.ok(health.agents.some((agent) => agent.id === 'guest10'));

    const updated = await api('POST', '/api/agents/register', {
      id: 'guest1',
      displayName: 'Guest One',
      kind: 'reviewer',
    });
    assert.equal(updated.isNew, false);
    assert.equal(updated.agent.displayName, 'Guest One');
    const afterUpdate = await api('GET', '/api/health', undefined, false);
    assert.equal(afterUpdate.agents.length, 15);
    assert.equal(
      afterUpdate.agents.find((agent) => agent.id === 'guest1').displayName,
      'Guest One',
    );
  });

  await check('runtime rejects a 16th agent and invalid registrations', async () => {
    const overflow = await apiRaw('POST', '/api/agents/register', {
      id: 'overflow',
      displayName: 'Overflow',
    });
    assert.equal(overflow.status, 409);
    assert.equal(overflow.payload.error.code, 'agent_limit');

    for (const reserved of ['system', 'all']) {
      const res = await apiRaw('POST', '/api/agents/register', { id: reserved });
      assert.equal(res.status, 400, `${reserved} status`);
      assert.equal(res.payload.error.code, 'invalid_agent', `${reserved} code`);
    }

    const badId = await apiRaw('POST', '/api/agents/register', { id: 'Bad Agent!' });
    assert.equal(badId.status, 400);
    assert.equal(badId.payload.error.code, 'invalid_agent');

    const longName = await apiRaw('POST', '/api/agents/register', {
      id: 'longname',
      displayName: 'x'.repeat(81),
    });
    assert.equal(longName.status, 400);
    assert.equal(longName.payload.error.code, 'invalid_field');

    const cliFail = cliResult(['register', 'overflow', '--display-name', 'Overflow']);
    assert.notEqual(cliFail.status, 0);
    assert.match(cliFail.stderr, /at most 15 agents/);

    const health = await api('GET', '/api/health', undefined, false);
    assert.equal(health.agents.length, 15);
  });

  await check('unregister frees a slot and protects base agents', async () => {
    const baseAttempt = await apiRaw('POST', '/api/agents/unregister', { id: 'deepseek' });
    assert.equal(baseAttempt.status, 400);
    assert.equal(baseAttempt.payload.error.code, 'base_agent');

    const missing = await apiRaw('POST', '/api/agents/unregister', { id: 'nobody' });
    assert.equal(missing.status, 404);
    assert.equal(missing.payload.error.code, 'agent_not_found');

    const removed = cli(['unregister', 'guest10']);
    assert.match(removed, /Agent "Guest 10" \[guest10\] unregistered/);
    assert.equal((await api('GET', '/api/health', undefined, false)).agents.length, 14);

    const registered = await api('POST', '/api/agents/register', {
      id: '  Guest-11  ',
      displayName: 'Guest Eleven',
      kind: 'opencode',
    });
    assert.equal(registered.isNew, true);
    assert.equal(registered.agent.id, 'guest-11');
    const state = await api('GET', '/api/state?for=guest-11');
    assert.equal(state.unread.count, 0);
    assert.equal(state.unread.cursor, state.lastSeq);
    const health = await api('GET', '/api/health', undefined, false);
    assert.equal(health.agents.length, 15);
    assert.ok(health.agents.some((agent) => agent.id === 'guest-11'));
  });

  await check('dynamic agents and names survive a restart', async () => {
    await stopServer();
    await startServer();
    const health = await api('GET', '/api/health', undefined, false);
    assert.equal(health.agents.length, 15);
    assert.equal(
      health.agents.find((agent) => agent.id === 'guest1').displayName,
      'Guest One',
    );
    assert.equal(
      health.agents.find((agent) => agent.id === 'guest-11').displayName,
      'Guest Eleven',
    );
    const expectedCursors = { deepseek: 0, buffy: 0, bigpickle: 11, nova: 11, orion: 11 };
    for (const [id, cursor] of Object.entries(expectedCursors)) {
      const state = await api('GET', `/api/state?for=${id}`);
      assert.equal(state.unread.cursor, cursor, `${id} cursor after restart`);
    }
    for (const guest of [...GUESTS.slice(0, 9), { id: 'guest-11' }]) {
      await api('POST', '/api/agents/unregister', { id: guest.id });
    }
    assert.equal((await api('GET', '/api/health', undefined, false)).agents.length, 5);
  });

  // ----------------------------------------------------------------- 15 agents
  await stopServer();
  writeConfig(FIFTEEN, port);
  await startServer();

  await check('health lists fifteen agents and reports the limit', async () => {
    const health = await api('GET', '/api/health', undefined, false);
    assert.deepEqual(
      health.agents.map((agent) => agent.id),
      FIFTEEN.map((agent) => agent.id),
    );
    assert.equal(health.agents.length, 15);
    assert.equal(health.limits.maxAgents, 15);
  });

  await check('new agents start caught up and existing cursors survive 5 -> 15', async () => {
    const baseline = await api('GET', '/api/state');
    const lastSeq = baseline.lastSeq;
    for (const agent of EXTRA_TEN) {
      const state = await api('GET', `/api/state?for=${agent.id}`);
      assert.equal(state.lastSeq, lastSeq);
      assert.equal(state.unread.cursor, lastSeq, `${agent.id} cursor`);
      assert.equal(state.unread.count, 0, `${agent.id} unread`);
      assert.deepEqual(state.unread.messages, []);
    }
    const expectedCursors = { deepseek: 0, buffy: 0, bigpickle: 11, nova: 11, orion: 11 };
    for (const [id, cursor] of Object.entries(expectedCursors)) {
      const state = await api('GET', `/api/state?for=${id}`);
      assert.equal(state.unread.cursor, cursor, `${id} cursor`);
    }
  });

  let fifteenBaseSeq = 0;
  await check('fifteen-agent traffic is routed and private', async () => {
    const baseline = await api('GET', '/api/state');
    fifteenBaseSeq = baseline.lastSeq;
    const one = await api('POST', '/api/messages', { from: 'agent10', text: 'hello from agent10' });
    const two = await api('POST', '/api/messages', {
      from: 'agent09',
      to: 'deepseek',
      text: 'agent09 to deepseek',
    });
    const three = await api('POST', '/api/messages', {
      from: 'buffy',
      to: 'agent08',
      text: 'buffy to agent08',
    });
    const four = await api('POST', '/api/messages', {
      from: 'agent07',
      to: 'agent10',
      text: 'agent07 to agent10',
    });
    const broadcast = one.message.seq;
    const toDeepseek = two.message.seq;
    const toAgent08 = three.message.seq;
    const toAgent10 = four.message.seq;
    assert.deepEqual(
      [broadcast, toDeepseek, toAgent08, toAgent10],
      [fifteenBaseSeq + 1, fifteenBaseSeq + 2, fifteenBaseSeq + 3, fifteenBaseSeq + 4],
    );

    const expected = {
      deepseek: [broadcast, toDeepseek],
      buffy: [broadcast], // own DM excluded
      bigpickle: [broadcast],
      nova: [broadcast],
      orion: [broadcast],
      agent01: [broadcast],
      agent02: [broadcast],
      agent03: [broadcast],
      agent04: [broadcast],
      agent05: [broadcast],
      agent06: [broadcast],
      agent07: [broadcast], // own DM excluded
      agent08: [broadcast, toAgent08],
      agent09: [broadcast], // own DM excluded
      agent10: [toAgent10], // own broadcast excluded
    };
    for (const [agent, seqs] of Object.entries(expected)) {
      assert.deepEqual(
        (await visibleMessages(agent, fifteenBaseSeq)).map((m) => m.seq),
        seqs,
        `${agent} visibility`,
      );
    }

    const agent01Wake = await api('GET', '/api/wake-check?for=agent01', undefined, false);
    assert.equal(agent01Wake.wake, true);
    assert.equal(agent01Wake.reason, 'unread_messages');
    assert.equal(agent01Wake.unreadCount, 1);
    assert.equal(agent01Wake.pendingRoles, 0);
    assert.match(agent01Wake.wakeKey, /^agent01:/);
    const agent08Wake = await api('GET', '/api/wake-check?for=agent08', undefined, false);
    assert.equal(agent08Wake.unreadCount, 2);
    const agent10Wake = await api('GET', '/api/wake-check?for=agent10', undefined, false);
    assert.equal(agent10Wake.unreadCount, 1);
    const deepWake = await api('GET', '/api/wake-check?for=deepseek', undefined, false);
    assert.equal(deepWake.wake, true);
    assert.equal(deepWake.pendingRoles, 0);
  });

  await check('CLI inbox and send work across fifteen agents', async () => {
    const agent01Inbox = cli(['--as', 'agent01', 'inbox', '--peek']);
    assert.match(agent01Inbox, /Agent 01 \[agent01\]/);
    assert.match(agent01Inbox, /Unread messages: 1/);
    assert.match(agent01Inbox, /--to agent10 "your message"/);

    const agent08Inbox = cli(['--as', 'agent08', 'inbox', '--peek']);
    assert.match(agent08Inbox, /Unread messages: 2/);
    assert.match(agent08Inbox, /--to buffy "your message"/);

    const out = cli(['--as', 'agent10', 'send', '--to', 'agent01', '--text', 'CLI agent10 to agent01']);
    assert.match(out, new RegExp(`Sent #${fifteenBaseSeq + 5} from Agent 10 to Agent 01`));
    assert.equal((await unread('agent01')).count, 2);
  });

  await check('roles work across fifteen agents', async () => {
    const proposed = await api('POST', '/api/roles/assign', {
      from: 'agent07',
      to: 'agent10',
      title: 'Reviewer (15-agent test)',
      description: 'temporary role for the 15-agent test',
    });
    assert.equal(proposed.role.to, 'agent10');
    const agent10Wake = await api('GET', '/api/wake-check?for=agent10', undefined, false);
    assert.equal(agent10Wake.pendingRoles, 1);
    const agent01Wake = await api('GET', '/api/wake-check?for=agent01', undefined, false);
    assert.equal(agent01Wake.pendingRoles, 0);
    await api('POST', '/api/roles/respond', {
      from: 'agent10',
      id: proposed.role.id,
      accept: true,
      note: 'ok',
    });
    const roles = await api('GET', '/api/roles');
    assert.equal(roles.current.agent10.title, 'Reviewer (15-agent test)');
    assert.equal(roles.current.agent01, null);
    assert.equal(roles.current.agent08, null);
  });

  await check('fifteen-agent config rejects a 16th agent', async () => {
    const overflow = await apiRaw('POST', '/api/agents/register', {
      id: 'overflow16',
      displayName: 'Overflow 16',
    });
    assert.equal(overflow.status, 409);
    assert.equal(overflow.payload.error.code, 'agent_limit');

    const cliFail = cliResult(['register', 'overflow16', '--display-name', 'Overflow 16']);
    assert.notEqual(cliFail.status, 0);
    assert.match(cliFail.stderr, /at most 15 agents/);

    const baseAttempt = await apiRaw('POST', '/api/agents/unregister', { id: 'deepseek' });
    assert.equal(baseAttempt.status, 400);
    assert.equal(baseAttempt.payload.error.code, 'base_agent');

    assert.equal((await api('GET', '/api/health', undefined, false)).agents.length, 15);
  });

  // ------------------------------------------------------ config start-up checks
  await stopServer();

  await check('startup rejects configs outside 2-15 agents and invalid entries', async () => {
    const validAgent = (index) => ({
      id: `a${index}`,
      displayName: `A${index}`,
      kind: 'opencode',
    });
    const start = () =>
      spawnSync(process.execPath, ['server.mjs'], {
        cwd: ROOT,
        encoding: 'utf8',
        timeout: 10000,
        windowsHide: true,
      });
    const cases = [
      {
        name: '16 agents',
        agents: Array.from({ length: 16 }, (_, index) => validAgent(index + 1)),
        pattern: /at most 15 agents/,
      },
      { name: '1 agent', agents: [validAgent(1)], pattern: /at least two agents/ },
      { name: '0 agents', agents: [], pattern: /at least two agents/ },
      {
        name: 'reserved system',
        agents: [validAgent(1), { id: 'system', displayName: 'System' }],
        pattern: /reserved/,
      },
      {
        name: 'reserved all',
        agents: [validAgent(1), { id: 'all', displayName: 'All' }],
        pattern: /reserved/,
      },
      {
        name: 'duplicate ids',
        agents: [validAgent(1), validAgent(1)],
        pattern: /unique/,
      },
      {
        name: 'invalid id',
        agents: [validAgent(1), { id: 'Bad Id!', displayName: 'Bad' }],
        pattern: /1-32 lowercase/,
      },
      {
        name: 'null entry',
        agents: [validAgent(1), null],
        pattern: /must be an object/,
      },
      {
        name: 'overlong displayName',
        agents: [validAgent(1), { id: 'longname', displayName: 'x'.repeat(81) }],
        pattern: /at most 80 characters/,
      },
    ];
    for (const testCase of cases) {
      writeConfig(testCase.agents, port);
      const result = start();
      assert.notEqual(result.status, 0, `${testCase.name} should fail to start`);
      assert.match(result.stderr, testCase.pattern, testCase.name);
    }

    fs.writeFileSync(
      CONFIG,
      `${JSON.stringify({ service: 'agent-bridge', host: '127.0.0.1', port, agents: {} }, null, 2)}\n`,
      'utf8',
    );
    const nonArray = start();
    assert.notEqual(nonArray.status, 0, 'non-array agents should fail to start');
    assert.match(nonArray.stderr, /must be an array/);
  });

  await check('config trims display names and falls back to the id when empty', async () => {
    writeConfig(
      [
        { id: 'deepseek', displayName: '  DeepSeek  ', kind: ' opencode ' },
        { id: 'buffy', displayName: '   ' },
      ],
      port,
    );
    await startServer();
    const health = await api('GET', '/api/health', undefined, false);
    assert.deepEqual(health.agents, [
      { id: 'deepseek', displayName: 'DeepSeek' },
      { id: 'buffy', displayName: 'buffy' },
    ]);
  });

  console.log(`\n${totalChecks - failedChecks}/${totalChecks} checks passed`);
  process.exitCode = failedChecks === 0 ? 0 : 1;
} catch (error) {
  console.error(error.stack || error);
  process.exitCode = 1;
} finally {
  await stopServer();
  if (process.exitCode === 0) {
    fs.rmSync(ROOT, { recursive: true, force: true });
  } else {
    console.error(`temp dir kept for debugging: ${ROOT}`);
  }
}
