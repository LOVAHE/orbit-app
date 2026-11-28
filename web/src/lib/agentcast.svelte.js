import { app } from "./store.svelte.js";
import { agents } from "./agents.svelte.js";
import { chatOf, chats, errOf, send, setDir, stop, fresh } from "./agentchat.svelte.js";
import { api } from "./util.js";
import { waitingAsk } from "./agentchat.svelte.js";

export const PARALLEL = 8;

let opener = null;
export const setAgentCastOpener = f => (opener = f);
export const openAgentCast = () => opener && opener();

export const batch = $state({ pick: {}, agent: {}, text: "", dir: "~", phase: "edit", plan: [], bad: "", rows: [], reply: "" });

export function chatAgents(id) {
  const cur = agents[id];
  const r = cur && cur.report;
  return r ? r.agents.filter(a => a.checked && a.installed && a.chat && a.path) : [];
}

export function agentFor(id) {
  const list = chatAgents(id);
  if (!list.length) return null;
  const cur = agents[id].report;
  return list.find(a => a.id === batch.agent[id]) || list.find(a => a.id === cur.chat_preferred) || list[0];
}

const brief = a => ({ id: a.id, name: a.name, path: a.path, version: a.version || "" });
const serverOf = id => app.vault.servers.find(s => s.id === id);

export async function check(targets, dir) {
  const out = await Promise.all(
    targets.map(async ({ server, agent }) => {
      const c = chatOf(server, agent);
      try {
        const r = await api("/agentchat", { dry: true, id: server.id, agent: agent.id, path: agent.path, dir, resume: null });
        return { id: server.id, name: server.name || server.host, agent: brief(agent), argv: r.argv, error: "" };
      } catch (e) {
        return { id: server.id, name: server.name || server.host, agent: brief(agent), argv: null, error: e.message || "error" };
      }
    }),
  );
  return out;
}

export function makeRow(p) {
  return { id: p.id, name: p.name, agent: p.agent, state: "wait", reason: "", code: "", run: 0, t0: 0, ms: 0 };
}

function outcome(row, c) {
  const mine = c.items.filter(x => x.run === row.run);
  const stopped = mine.find(x => x.t === "stop");
  const err = mine.find(x => x.t === "err");
  const done = mine.find(x => x.t === "done");
  if (stopped) return ["stopped", ""];
  if (err) return ["failed", errOf(err)];
  if (done && !done.ok) return ["failed", done.text || ""];
  return ["done", ""];
}

async function runOne(row, prompt, dir, first) {
  const server = serverOf(row.id);
  if (!server) {
    row.state = "failed";
    row.code = "not_connected";
    return;
  }
  const c = chatOf(server, row.agent);
  if (first) fresh(server, row.agent, c);
  if (dir != null && dir !== c.dir) setDir(server, row.agent, c, dir);
  row.state = "run";
  row.t0 = Date.now();
  const before = c.n;
  const going = send(server, row.agent, c, prompt);
  if (c.n !== before) row.run = c.n;
  const sent = await going;
  row.ms = Date.now() - row.t0;
  if (!sent) {
    row.state = "failed";
    row.code = "busy";
    return;
  }
  [row.state, row.reason] = outcome(row, c);
}

export async function runAll(rows, prompt, dir, first) {
  let next = 0;
  const worker = async () => {
    while (next < rows.length) {
      const row = rows[next++];
      if (row.state !== "wait") continue;
      await runOne(row, prompt, dir, first);
    }
  };
  await Promise.all(Array.from({ length: Math.min(PARALLEL, rows.length) }, worker));
}

function chatOfRow(row) {
  const server = serverOf(row.id);
  return server ? chatOf(server, row.agent) : null;
}

export const shownChat = row => chats[row.id + ":" + row.agent.id] || null;

export function stopRow(row) {
  if (row.state === "wait") {
    row.state = "stopped";
    return;
  }
  const c = row.state === "run" ? chatOfRow(row) : null;
  if (c) stop(c);
}

export const stopRows = rows => rows.forEach(stopRow);

export function latest(row) {
  const c = row.run ? shownChat(row) : null;
  if (!c) return "";
  for (let i = c.items.length - 1; i >= 0; i--) {
    const it = c.items[i];
    if (it.run !== row.run) break;
    if (it.t === "text" && it.text.trim()) return it.text;
  }
  return "";
}

export async function launch(rows, prompt, dir, first = true) {
  batch.rows = rows;
  batch.phase = "run";
  await runAll(batch.rows, prompt, dir, first);
  batch.phase = "done";
}

export function again(prompt) {
  if (batch.phase !== "done" || !batch.rows.length || !prompt.trim()) return;
  for (const r of batch.rows) Object.assign(r, { state: "wait", reason: "", code: "", run: 0, t0: 0, ms: 0 });
  return launch(batch.rows, prompt, null, false);
}

export const askOf = row => (row.state === "run" && row.run ? waitingAsk(shownChat(row), row.run) : null);
