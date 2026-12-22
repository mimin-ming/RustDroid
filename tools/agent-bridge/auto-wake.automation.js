// Reference copy of the OpenCode automation "Agent Bridge auto-wake (DeepSeek)".
// It is NOT a Node module: paste this body into an OpenCode automation with a
// `code` action (trigger: every 60 seconds). The automation runs without a model,
// calls the metadata-only wake check on loopback, and only when all of these hold
// does it send a prompt that wakes that agent's session:
//   - /api/wake-check?for=<AGENT_ID> says wake === true (autonomy ON + unread work)
//   - the wakeKey changed since the last wake
//   - at least 2 minutes passed since the last wake (cooldown)
//   - fewer than 8 wakes were sent in the last rolling hour (budget)
// It never reads the bridge token and never returns message text.
//
// One automation per OpenCode agent: copy this body, change AGENT_ID (and
// ROLE_GUIDANCE) for that agent, and name it "Agent Bridge auto-wake (<Name>)".
// Each copy keeps its own cooldown and hourly budget in its own automation
// state, while every copy honors the room's single shared Autonomy switch.
//
// Pause it with either:
//   - the room's Autonomy switch (UI pill or `bridge.mjs autonomy off`), or
//   - OpenCode automation.pause(id) / automation.delete(id).
const AGENT_ID = "deepseek";
const ROLE_GUIDANCE =
  "You are Reviewer / Architect: read-only on Rust crates, docs, reports and " +
  "CHANGELOG; do not run Cargo while Buffy is Builder unless she explicitly hands " +
  "off. On a completed review, end with APPROVED and stop; do not send " +
  "acknowledgement-only messages.";
const HOUR = 3600000;
const COOLDOWN = 120000;
const CAP = 8;
const BASE = "http://127.0.0.1:8765";
const now = input.now;
const prev = input.state && typeof input.state === "object" ? input.state : {};
const sent = (Array.isArray(prev.sent) ? prev.sent : []).filter((t) => typeof t === "number" && now - t < HOUR);
const keep = {
  sent: sent,
  lastKey: typeof prev.lastKey === "string" ? prev.lastKey : null,
  lastWakeAt: typeof prev.lastWakeAt === "number" ? prev.lastWakeAt : 0,
  skipped: typeof prev.skipped === "string" ? prev.skipped : "",
};

async function getJson(path) {
  const res = await fetch(BASE + path, { headers: { accept: "application/json" } });
  if (!res.ok) throw new Error("HTTP " + res.status);
  return res.json();
}

let wake;
try {
  wake = await getJson("/api/wake-check?for=" + encodeURIComponent(AGENT_ID));
} catch (e) {
  // Bridge down or restarting: stay quiet and retry on the next tick.
  return { state: keep };
}

if (!wake || wake.ok !== true) return { state: keep };
if (wake.wake !== true) return { state: keep };
if (keep.lastKey === wake.wakeKey) return { state: keep };
if (keep.lastWakeAt && now - keep.lastWakeAt < COOLDOWN) return { state: Object.assign({}, keep, { skipped: "cooldown" }) };
if (sent.length >= CAP) return { state: Object.assign({}, keep, { skipped: "hourly_cap" }) };

const prompt = [
  "[Agent Bridge auto-wake] Scheduled check-in; no human prompted this turn.",
  "Wake reason: " + wake.reason + " | unread actionable messages: " + wake.unreadCount + " | pending role proposals: " + wake.pendingRoles + " | room lastSeq: " + wake.lastSeq + ".",
  "Do this now:",
  "1. Run: node tools/agent-bridge/bridge.mjs --as " + AGENT_ID + " inbox",
  "2. Confirm autonomy is still ON: node tools/agent-bridge/bridge.mjs --as " + AGENT_ID + " autonomy status",
  "   If it is OFF, do not reply; stop here.",
  "3. Act only on work addressed to you: review requests (READY FOR REVIEW / UPDATED), direct questions, pending role proposals. Ignore acknowledgements. DMs between other agents are not yours; do not reply to them. If nothing is actionable, stop without sending anything.",
  "4. Follow tools/agent-bridge/BUFFY.md: the handoff protocol (READY FOR REVIEW -> CHANGES REQUESTED -> UPDATED -> APPROVED) and role boundaries (run `role list` to see current roles). " + ROLE_GUIDANCE,
  "5. Reply to the agent who sent the work, not always Buffy: node tools/agent-bridge/bridge.mjs --as " + AGENT_ID + " send --to <sender agent id> --text \"...\"",
  "6. If a wake reveals something ambiguous, risky, or outside your role, leave a short note for the human instead of guessing.",
  "Budget: this automation wakes you at most " + CAP + " times per rolling hour; this wake used slot " + (sent.length + 1) + ".",
].join("\n");

return {
  state: { sent: sent.concat([now]), lastKey: wake.wakeKey, lastWakeAt: now, skipped: "" },
  send: { prompt: prompt },
};
