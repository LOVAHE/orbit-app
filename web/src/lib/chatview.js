import { needsSignIn } from "./signin.js";

const SUB = new Set(["Task", "Agent", "agent", "spawn_agent", "send_input", "resume_agent", "wait", "close_agent"]);
const ERRLINE = /^\s*(?:error|fatal|panic|AGY_ERROR)\b|^\s*[A-Za-z]*Error:/i;
const STATUS = /^[A-Z][A-Z_]*$|^[a-z]+(?:_[a-z]+)+$/;
const KNOWN = new Set(["me", "text", "reason", "tool", "perm", "err", "done", "stop", "raw"]);

export const isCmd = it => !!(it.input && (it.input.command || it.input.CommandLine || it.input.cmd));
const isSub = it => it.t === "tool" && SUB.has(it.name);

function runs(items) {
  const out = [];
  let cur = null;
  items.forEach((it, i) => {
    if (!cur || it.run !== cur.run) out.push((cur = { run: it.run, list: [] }));
    cur.list.push([it, i]);
  });
  return out;
}

function failed(step) {
  return !!(step.it && step.it.t === "tool" && step.it.error) || step.kids.some(failed);
}

function stepCount(steps) {
  return steps.filter(s => s.k === "tool").length;
}

function kindsOf(steps) {
  const seen = new Map();
  for (const s of steps) {
    if (s.k !== "tool") continue;
    const n = s.it.name || "tool";
    seen.set(n, (seen.get(n) || 0) + 1);
  }
  return [...seen].map(([name, n]) => ({ name, n }));
}

function currentOf(steps) {
  for (let j = steps.length - 1; j >= 0; j--) {
    const s = steps[j];
    if (s.k === "tool" && !s.it.done) {
      const deeper = currentOf(s.kids);
      return deeper || s;
    }
  }
  const last = steps[steps.length - 1];
  return last ? (last.kids.length && last.k === "tool" && !last.it.done ? currentOf(last.kids) || last : last) : null;
}

export function lines(errs, extra, fmt) {
  const all = [];
  const add = x => {
    const v = (x || "").trim();
    if (v && !all.includes(v)) all.push(v);
  };
  extra.forEach(add);
  const rich = all.length;
  for (const e of errs) {
    const v = fmt(e);
    if (e.text && STATUS.test(e.text.trim()) && (rich || all.length)) continue;
    if (!e.text && (rich || all.length)) continue;
    add(v);
  }
  return all;
}

function buildRun(r, live, agentId, fmt) {
  const out = [];
  const tools = new Map();
  const errs = [];
  const extra = [];
  const raws = [];
  let done = null;
  let stop = null;
  let seg = null;
  for (const [it] of r.list) {
    if (it.t === "done") done = it;
    else if (it.t === "stop") stop = it;
    else if (it.t === "err") errs.push(it);
  }
  if (done) live = false;
  const bad = done ? !done.ok : errs.length > 0;
  const close = () => {
    if (seg && (seg.steps.length || seg.pins.length)) out.push(seg);
    seg = null;
  };
  const add = (step, i, at) => {
    if (!seg) seg = { k: "acts", key: "a" + i, steps: [], pins: [], start: at || 0 };
    seg.steps.push(step);
  };
  const childOf = it => (it.parent && tools.has(it.parent) ? tools.get(it.parent) : null);
  for (const [it, i] of r.list) {
    const host = childOf(it);
    if (it.t === "me") {
      close();
      out.push({ k: "me", it, i });
    } else if (it.t === "text") {
      if (host) host.kids.push({ k: "text", it, i, kids: [] });
      else if (!(it.text || "").trim()) continue;
      else if (bad && needsSignIn(agentId, [it.text])) extra.push(it.text);
      else {
        close();
        out.push({ k: "text", it, i });
      }
    } else if (it.t === "reason") {
      const step = { k: "reason", it, i, kids: [] };
      if (host) host.kids.push(step);
      else add(step, i, it.at);
    } else if (it.t === "tool") {
      const step = { k: "tool", it, i, kids: [], sub: isSub(it) };
      if (it.id) tools.set(it.id, step);
      if (host) host.kids.push(step);
      else add(step, i, it.at);
    } else if (it.t === "perm") {
      if (!seg) seg = { k: "acts", key: "a" + i, steps: [], pins: [], start: it.at || 0 };
      seg.pins.push({ it, i });
    } else if (it.t === "raw") {
      if (it.kind === "text" && ERRLINE.test(it.text || "")) extra.push(it.text);
      else raws.push(it);
    } else if (it.t === "done") {
      if (it.text && bad) extra.push(it.text);
      else if (it.text) {
        close();
        out.push({ k: "text", it: { ...it, t: "text" }, i });
      }
    } else if (!KNOWN.has(it.t)) {
      close();
      out.push({ k: "item", it, i });
    }
  }
  close();
  let lastActs = -1;
  out.forEach((n, j) => n.k === "acts" && (lastActs = j));
  out.forEach((n, j) => {
    if (n.k !== "acts") return;
    const next = out.slice(j + 1).find(x => x.it && x.it.at);
    const end = next ? next.it.at : done ? done.at : stop ? stop.at : 0;
    n.live = live && j === lastActs && !out.slice(j + 1).some(x => x.k === "text");
    n.n = stepCount(n.steps);
    n.kinds = kindsOf(n.steps);
    n.fail = n.steps.filter(failed).length;
    n.thought = n.steps.every(s => s.k === "reason");
    n.end = n.live ? 0 : end;
    n.current = n.live ? currentOf(n.steps) : null;
    const denied = new Set(n.pins.map(p => p.it.tool));
    n.pinned = n.steps.filter(s => failed(s) && !(s.it && denied.has(s.it.name)));
  });
  const errLines = errs.length || extra.length ? lines(errs, extra, fmt) : [];
  const signin = errLines.length > 0 && needsSignIn(agentId, errLines);
  if (errLines.length) out.push({ k: "err", key: "e" + r.list[0][1], lines: errLines, signin, warn: !bad && !!done });
  if (!live && (done || stop || raws.length || bad)) {
    const foot = { done, stop, bad, raws, key: "f" + r.list[0][1] };
    const tail = out[out.length - 1];
    if (tail && (tail.k === "text" || tail.k === "err")) tail.foot = foot;
    else out.push({ k: "foot", foot, key: foot.key });
  }
  return out;
}

export function view(items, { running, agentId, fmt }) {
  const all = runs(items || []);
  const out = [];
  all.forEach((r, j) => out.push(...buildRun(r, running && j === all.length - 1, agentId, fmt)));
  return out;
}

export function liveStep(nodes) {
  for (let j = nodes.length - 1; j >= 0; j--) {
    const n = nodes[j];
    if (n.k === "me") return null;
    if (n.k === "text") return { k: "text" };
    if (n.k === "acts" && n.live) return n.current;
  }
  return null;
}

export function runStart(items) {
  for (let j = items.length - 1; j >= 0; j--) if (items[j].t === "me") return items[j].at || 0;
  return 0;
}
