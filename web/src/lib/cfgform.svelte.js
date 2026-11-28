import { api } from "./util.js";

export const formModel = (path, form, text, base) => api("/cfgform/model", { path, form, text, base });
export const formApply = (path, form, text, base, edits) => api("/cfgform/apply", { path, form, text, base, edits });

export const TITLES = { sshd: "fm.g.settings", ssh: "fm.g.settings", sysctl: "fm.g.settings", env: "fm.g.vars", crontab: "fm.g.jobs", syscron: "fm.g.jobs", hosts: "fm.g.hosts", fstab: "fm.g.mounts", nginx: "fm.g.settings", compose: "fm.g.top" };
export const FLAGS = { listen: ["ssl", "http2", "default_server"], upsrv: ["backup", "down"] };
export const SUBF = { listen: ["addr", "port"], upsrv: ["addr", "weight"] };
export const FIVE = ["fm.c.min", "fm.c.hour", "fm.c.dom", "fm.c.mon", "fm.c.dow"];

const two = n => String(n).padStart(2, "0");

export function schedText(t, s, raw) {
  if (!s) return raw;
  const hm = `${two(s.h ?? 0)}:${two(s.m ?? 0)}`;
  switch (s.k) {
    case "every":
      return s.n === 1 ? t("fm.s.every1") : t("fm.s.every", { n: s.n });
    case "hours":
      return t("fm.s.hours", { n: s.n, m: two(s.m) });
    case "hourly":
      return t("fm.s.hourly", { m: two(s.m) });
    case "daily":
      return t("fm.s.daily", { t: hm });
    case "weekly":
      return t("fm.s.weekly", { d: t(`fm.d${s.d}`), t: hm });
    case "monthly":
      return t("fm.s.monthly", { day: s.day, t: hm });
    case "reboot":
      return t("fm.s.reboot");
    case "yearly":
      return t("fm.s.yearly");
    default:
      return raw;
  }
}

export const errKey = code => `fm.e.${code === "tpl" ? "value" : code}`;
