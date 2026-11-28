import { api, b64u, enc } from "./util.js";
import { logAction } from "./alerts.svelte.js";
import { keepVersion } from "./configs.svelte.js";
import { diffLines } from "./diff.js";

const KIND = { rename: "save.rename", copy: "save.copy", sudo: "save.install" };
const visuals = [];
let opener = null;
let seed = null;

export const setEditOpener = f => (opener = f);
export const openEditor = (id, path, text) => {
  seed = typeof text === "string" ? { id, path, text } : null;
  if (opener) opener(id, path);
};

export function takeSeed(id, path) {
  const s = seed && seed.id === id && seed.path === path ? seed.text : null;
  seed = null;
  return s;
}

export const registerVisual = entry => visuals.push(entry);
export const visualFor = (path, text, target) => visuals.find(v => v.test(path, text, target)) || null;

const lifted = new Set();
const liftKey = (server, path) => server.id + "\n" + path;

export async function openFile(server, path, root = false) {
  const k = liftKey(server, path);
  if (root) lifted.add(k);
  let r = lifted.has(k) ? null : await api("/view", { id: server.id, kind: "configs.open", a: path });
  if (!r || r.state === "unreadable") {
    lifted.add(k);
    r = await api("/view", { id: server.id, kind: "configs.root", a: path });
    if (r.path && r.path !== path) lifted.add(liftKey(server, r.path));
  }
  return { ...r, asked: path };
}

export const textOf = target => (target.eol === "crlf" ? target.text.replace(/\r\n/g, "\n") : target.text);
const wire = (target, text) => (target.eol === "crlf" ? text.replace(/\n/g, "\r\n") : text);

export function changedLines(before, after) {
  if (before === after) return 0;
  let n = 0;
  let del = 0;
  let add = 0;
  for (const l of [...diffLines(before, after), { k: " " }]) {
    if (l.k === "-") del++;
    else if (l.k === "+") add++;
    else {
      n += Math.max(del, add);
      del = add = 0;
    }
  }
  return n || 1;
}

const actOf = (server, target, dry) => ({ id: server.id, kind: KIND[target.how], a: target.path, b: target.tmp, c: `${target.mode} ${target.uid} ${target.gid}`, sudo: target.how === "sudo", dry });

export const planSave = async (server, target) => (await api("/act", actOf(server, target, true))).command;

async function upload(server, tmp, bytes) {
  const meta = { id: server.id, part: tmp, path: "", offset: 0, total: bytes.length };
  const r = await fetch("/api/files/chunk", { method: "POST", credentials: "same-origin", headers: { "content-type": "application/octet-stream", "x-orbit-meta": b64u(enc(JSON.stringify(meta))) }, body: bytes });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || "not_saved");
  if (j.size !== bytes.length) throw new Error("not_saved");
}

const refusedSudo = out => /sudo:|sudo: not found|sudo: command not found|is not allowed to execute|not in the sudoers|may not run sudo/i.test(out || "");

export async function saveText(server, target, after) {
  const now = await openFile(server, target.path);
  if (now.state !== "ok" || now.hash !== target.hash || now.mode !== target.mode || now.uid !== target.uid || now.gid !== target.gid || now.how !== target.how) return { state: "conflict", now };
  await keepVersion(server, { ...now, path: target.asked || now.path });
  const sent = wire(target, after);
  await upload(server, target.tmp, enc(sent));
  const res = await api("/act", actOf(server, target, false));
  if (!res.ok) {
    logAction(server, res.command, false);
    return { state: target.how === "sudo" && refusedSudo(res.output) ? "refused" : "failed", command: res.command, output: res.output };
  }
  const check = await openFile(server, target.path).catch(() => null);
  const same = !!check && check.state === "ok" && check.text === sent;
  logAction(server, res.command, same);
  return same ? { state: "saved", command: res.command, now: check } : { state: "mismatch", command: res.command, now: check };
}
