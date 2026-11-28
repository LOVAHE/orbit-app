const q = new URLSearchParams(location.search);
let saved = null;
try {
  saved = localStorage.getItem("orbit.lang");
} catch (e) {}

export const loc = $state({ I: window.i18n(q.get("lang") || saved || (navigator.language || "en").slice(0, 2)) });
document.documentElement.lang = loc.I.lang;

export const t = (key, vars) => loc.I.t(key, vars);
export const fmt = () => loc.I;

export function setLang(lang, remember) {
  loc.I = window.i18n(lang);
  document.documentElement.lang = loc.I.lang;
  if (remember) {
    try {
      localStorage.setItem("orbit.lang", loc.I.lang);
    } catch (e) {}
  }
}

const ERR = {
  bad_code: "app.badcode", closed: "app.closed", key_refused: "b.auth", timeout: "b.slow", refused: "b.shut", wrong_password: "b.pwno", password_off: "b.pwoff", needs_code: "b.code", unreachable: "b.offline", not_public: "b.private",
  host_key_changed: "b.hostkey", bad_key: "app.badkey", noprf: "app.noprf", bad_place: "app.location", badfile: "app.badfile",
  busy: "app.later", not_connected: "cast.off", mail_failed: "app.later", bad_email: "app.bademail",
  ssh_lockout: "fw.lockout", fw_gone: "fw.gone", bad_port: "fw.badport", bad_source: "fw.badsrc", bad_service: "fw.badsvc", bad_zone: "fw.badzone", act_changed: "act.changed",
  fw_noundo: "fw.noundo",
  fw_busy: "fw.held",
  too_big: "app.toobig", dest_exists: "fo.exists", protected: "fo.protected", bad_name: "fo.badname", bad_dest: "fo.baddest",
  act_gone: "act.gone", no_unit: "act.nounit", md_busy: "tp.busy", bad_snap: "zf.bad", bad_value: "act.badval", absent: "act.absent",
  pkg_busy: "pk.busy", pkg_lost: "pk.lost", pkg_failed: "app.failed",
  pkg_foreign: "pk.foreign",
  sudo_off: "sd.off",
};

export function errText(code, server) {
  return t(ERR[code] || "app.failed", { user: server ? server.user : "", host: server ? server.host : "", t: "" }).replace(/ · $/, "");
}
