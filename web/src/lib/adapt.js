import { app, data } from "./store.svelte.js";
import { errText, fmt, t } from "./i18n.svelte.js";
import { alertsOf, ruleOf } from "./alerts.svelte.js";
import { series } from "./conn.js";
import { pctOf } from "./util.js";

const CAP_LABEL = { "storage.btrfs": "Btrfs", "storage.lvm": "LVM", "storage.zfs": "ZFS", "storage.mdraid": "MD RAID", "cpu.usage": "CPU", "mem.info": "Memory" };
const CAP_KEY = { "containers.docker": "cap.docker", "sensors.rapl": "cap.rapl", "sensors.ipmi": "cap.ipmi", "storage.smart": "cap.smart", "system.journal": "cap.journal" };
const ORDER = ["physical", "bond", "bridge", "vlan", "vpn", "loopback"];
const limitOf = x => x.crit || x.limit || x.max || 95;
const speedText = v => (v >= 1000 ? v / 1000 + " Gb" : v + " Mb");
export const joinDot = a => a.filter(Boolean).join(" · ");
export const deg = (v, unit = "°") => (v == null ? "—" : Math.round(v) + unit);
const tempStatus = (gap, rule) => (!rule.on ? "" : gap <= 0 ? "down" : gap <= rule.v ? "warn" : "");

export function adapt(s) {
  const L = app.live[s.id];
  const D = data.get(s.id);
  if (!L || !D || !D.snap) return null;
  L.tick;
  const I = fmt();
  const d = D.snap;
  const range = app.view.range || 0;
  const rxs = range ? series(s.id, "rx", range) : null;
  const rmx = rxs ? Math.max(1, ...rxs) : 1;
  const h = d.host;
  const c = d.cpu;
  const m = d.mem;
  const st = d.storage;
  const net = d.net;
  const sy = d.system;
  const alerts = alertsOf(s);

  const temps = d.sensors.temps.map(x => ({ ...x, limit: limitOf(x), gap: limitOf(x) - x.c })).map(x => ({ ...x, status: tempStatus(x.gap, ruleOf(s, "temp", x.id)), short: x.label.replace(/ \(.*/, "") }));
  const hottest = [...temps].sort((a, b) => a.gap - b.gap);
  const fans = (d.sensors.fans || []).filter(f => !f.hidden).map(f => ({ name: f.label.replace(/ \(.*\)/, ""), where: /\(/.test(f.label) ? f.label.replace(/.*\((.*)\)/, "$1") : "", rpm: f.rpm }));
  const freq = c.freq_mhz && c.freq_mhz.length ? c.freq_mhz.reduce((a, b) => a + b, 0) / c.freq_mhz.length / 1000 : 0;
  const pools = (st.zfs ? st.zfs.pools : []).map(p => {
    const sc = p.scan;
    const scanning = sc && /scan|progress/.test(sc.state);
    const days = sc && sc.finished_ts ? Math.max(0, Math.floor((d.ts - sc.finished_ts) / 86400)) : null;
    return {
      ...p,
      errors: sc ? sc.errors || 0 : 0,
      scanText: !sc ? "" : scanning ? t("scrub.run", { p: I.num(sc.progress_pct || 0, 1), m: Math.round((sc.eta_s || 0) / 60) }) : days != null ? t("scrub.ago", { n: days }) : "",
      vdevs: p.vdevs.map(v => ({ ...v, children: (v.children || []).map(k => ({ ...k, errs: (k.read_errors || 0) + (k.write_errors || 0) + (k.cksum_errors || 0) })) })),
    };
  });
  const datasets = st.zfs ? [...st.zfs.datasets].sort((a, b) => b.used - a.used).slice(0, 12) : [];
  const ifaces = net.ifaces.map(f => ({ ...f, cls: f.class }));
  const shown = ifaces.filter(f => ORDER.includes(f.cls)).sort((a, b) => b.rx_bps + b.tx_bps - (a.rx_bps + a.tx_bps));
  const groups = [["vm", t("i.vm")], ["container", t("i.ctn")]].map(([k, label]) => ({ k, label, items: ifaces.filter(f => f.cls === k) })).filter(g => g.items.length);
  const nic = ifaces.find(f => f.cls === "physical" && f.state === "up");
  const usable = f => f.cls !== "loopback" && f.addrs.length;
  const upShown = shown.filter(f => usable(f) && f.state === "up");
  const top = (d.procs.top || []).map(p => ({ ...p, cpu: p.cpu_pct, mem: p.mem_pct, time_s: p.elapsed_s }));
  const rr = d.rootread || null;
  const rrNote = id => {
    const it = rr && rr.items[id];
    if (!it) return "";
    const why = { ok: t("rr.every", { n: Math.max(1, Math.round(rr.every_s / 60)) }), asleep: t("rr.asleep"), nosmart: t("rr.nosmart"), nocheck: t("rr.nocheck"), password: t("rr.pw"), nosudo: t("rr.nosudo"), timeout: t("rr.timeout"), failed: t("rr.failed") };
    return why[it.code] || it.msg || "";
  };
  const caps = Object.entries(d.availability).map(([id, a]) => {
    const obj = a.state && typeof a.state === "object";
    const state = obj ? Object.keys(a.state)[0] : a.state;
    const group = obj ? a.state[state] : null;
    const text = state === "needs_root" ? t("a.root") : state === "needs_sudo" ? t("a.sudo") : state === "needs_group" ? t("a.group", { g: group }) : t("a.absent");
    return { id, state, text, label: CAP_KEY[id] ? t(CAP_KEY[id]) : CAP_LABEL[id] || id, cmd: a.fix, note: rrNote(id), via: rr && rr.items[id] && ["ok", "asleep", "nosmart", "nocheck"].includes(rr.items[id].code) ? rr.via : "" };
  });
  const sleepNote = sm => (sm && (sm.asleep || sm.unchecked) ? joinDot([t(sm.asleep ? "sm.sleep" : "sm.nocheck"), sm.read_at ? t("y.ago", { v: I.dur(Math.max(60, Date.now() / 1000 - sm.read_at)) }) : ""]) : "");
  const cpuW = (d.sensors.power || []).filter(p => /^package/.test(p.label)).reduce((a, p) => (a == null ? 0 : a) + p.watts, null);
  const vols = [
    ...((st.lvm && st.lvm.vgs) || []).map(v => ({ id: "lvm:" + v.name, name: v.name, kind: "LVM", cap: pctOf(v.size - v.free, v.size), bad: false })),
    ...(st.btrfs || []).map(b => ({ id: "btrfs:" + b.mount, name: b.mount, kind: "Btrfs", cap: pctOf(b.used, b.size), bad: b.errors > 0 })),
  ];
  const cap = id => caps.find(a => a.id === id && a.state !== "available") || null;
  const models = Object.entries(st.devices.reduce((o, v) => ((o[v.model] = (o[v.model] || 0) + 1), o), {})).filter(([k]) => k && k !== "null").map(([k, n]) => `${n}× ${k}`).join(" · ");
  const ctn = d.containers || [];

  return {
    id: s.id,
    ts: d.ts,
    status: L.state === "live" ? (alerts.some(a => a.level === "down") ? "down" : alerts.length ? "warn" : "ok") : L.state === "connecting" ? "ok" : "down",
    alert: alerts[0] || null,
    error: L.error ? errText(L.error, s) : "",
    h,
    c,
    m,
    st,
    net,
    sy,
    th: net.tcp_health,
    ct: net.conntrack || { count: 0, max: 0 },
    sv: d.services,
    g: d.gpus[0] || null,
    procs: d.procs,
    hist: {
      cpu: range ? series(s.id, "cpu", range) : D.cpu,
      mem: range ? series(s.id, "mem", range) : D.mem,
      dsk: range ? series(s.id, "dsk", range) : D.dsk,
      rx: rxs ? rxs.map(v => (v / rmx) * 100) : D.rx,
    },
    osShort: h.os.name.replace(" GNU/Linux", "").replace(/ \(.*\)/, ""),
    cpuModel: (h.cpu_model || "").replace(/ \d+-Core Processor| Processor| with Radeon Graphics/g, ""),
    upText: t("uptime", { d: Math.floor(sy.uptime / 86400), h: Math.floor((sy.uptime % 86400) / 3600) }),
    freq,
    ghz: freq ? `${I.num(freq, 2)} GHz` : "",
    memP: pctOf(m.used, m.total),
    stoP: pctOf(st.summary.used, st.summary.total),
    temps,
    hottest,
    hot: hottest[0] || null,
    fans,
    allTemps: (d.sensors.all_temps && d.sensors.all_temps.length ? d.sensors.all_temps : d.sensors.temps).map(v => ({ ...v, limit: limitOf(v), usual: d.sensors.temps.some(x => x.id === v.id), status: tempStatus(limitOf(v) - v.c, ruleOf(s, "temp", v.id, d.sensors.temps.some(x => x.id === v.id))) })),
    power: d.sensors.power || [],
    allDatasets: st.zfs ? [...st.zfs.datasets].sort((a, b) => b.used - a.used) : [],
    hiddenTemps: Math.max(0, (d.sensors.all_temps || []).length - d.sensors.temps.length),
    pools,
    poolBad: pools.find(p => p.health !== "ONLINE") || null,
    datasets,
    datasetCount: st.zfs ? st.zfs.datasets.length : 0,
    maxDs: Math.max(1, ...datasets.map(x => x.used)),
    zfsVersion: st.zfs ? st.zfs.version : "",
    ioR: st.devices.reduce((a, v) => a + v.read_bps, 0),
    ioW: st.devices.reduce((a, v) => a + v.write_bps, 0),
    models,
    fs: st.fs.map(f => ({ ...f, pct: pctOf(f.used, f.size), inodes: pctOf(f.inodes_used, f.inodes_total) })),
    ifaces,
    shown,
    groups,
    nic,
    nicLine: nic ? joinDot([nic.name, nic.speed ? speedText(nic.speed) : "", nic.nic_model || nic.driver]) : "",
    nicSpeed: nic && nic.speed ? speedText(nic.speed) : "",
    ifsTop: (upShown.length ? upShown : ifaces.filter(usable)).slice(0, 4),
    ifCounts: [...ORDER, "vm", "container"].map(k => [k, ifaces.filter(f => f.cls === k).length]).filter(([, n]) => n).map(([k, n]) => `${n} ${t("cls." + k)}`).join(" · "),
    speedText,
    top,
    byMem: [...top].sort((a, b) => b.rss - a.rss),
    caps,
    cap,
    locked: caps.filter(a => a.state === "needs_group" || a.state === "needs_root" || a.state === "needs_sudo"),
    rooted: caps.filter(a => a.state === "available" && a.via),
    cpuW,
    vols,
    sleepNote,
    ctn: [...ctn].sort((a, b) => (a.state === "running") - (b.state === "running")).reverse(),
    ctnUp: ctn.filter(k => k.state === "running").length,
    user: sy.users && sy.users[0],
    fingerprint: s.pin || "",
    latency: L.latency,
    hop: L.hop,
    stale: L.state !== "live",
    age: L.state === "live" || !L.at ? 0 : Math.floor((Date.now() - L.at) / 60000),
  };
}

export function layout(x) {
  const have = { cpu: 1, mem: 1, net: 1, sto: 1, sen: !!x.hot, gpu: !!x.g, proc: x.top.length > 0, ifs: 1, tcp: 1, svc: !!x.sv, pool: x.pools.length > 0, ds: x.datasets.length > 0, dev: 1, fs: 1, ctn: !!x.cap("containers.docker") || x.ctn.length > 0, k8s: !!x.h.kube, sys: 1, acc: 1 };
  const span = {};
  const fit = (ids, weights) => {
    const live = ids.map((id, i) => [id, weights[i]]).filter(([id]) => have[id]);
    const tot = live.reduce((a, [, w]) => a + w, 0);
    let used = 0;
    live.forEach(([id, w], i) => {
      const n = i === live.length - 1 ? 12 - used : Math.max(2, Math.round((w / tot) * 12));
      used += n;
      span[id] = "s" + n;
    });
  };
  fit(["cpu", "mem", "net", "sto"], [3, 3, 3, 3]);
  fit(["sen", "gpu", "proc"], [4, 3, 5]);
  if (have.svc) Object.assign(span, { ifs: "s7 r2", tcp: "s5", svc: "s5" });
  else fit(["ifs", "tcp"], [7, 5]);
  fit(["pool", "ds"], [6, 6]);
  fit(["dev", "fs"], [6, 6]);
  if (have.ctn && have.k8s) {
    fit(["ctn", "k8s"], [6, 6]);
    fit(["sys", "acc"], [6, 6]);
  } else fit(["ctn", "k8s", "sys", "acc"], [4, 4, 4, 4]);
  const order = ["cpu", "mem", "net", "sto", "sen", "gpu", "proc", "ifs", "tcp", "svc", "pool", "ds", "dev", "fs", "ctn", "k8s", "sys", "acc"].filter(id => have[id]);
  const ix = {};
  order.forEach((id, i) => (ix[id] = String(i + 1).padStart(2, "0")));
  return { have, span, ix };
}
