const ROOT = new Set([
  "unit.start", "unit.stop", "unit.restart", "unit.reload", "site.reload", "log.vacuum", "log.logrotate", "port.stop", "port.restart",
  "timer.run", "timer.enable", "timer.disable", "zfs.snap", "zfs.destroy", "zfs.rollback", "pool.scrub", "pool.scrubstop", "md.check",
  "host.reboot", "fw.add", "fw.svc", "fw.delete", "fw.enable", "fw.disable", "fw.reload",
]);

export const sudoOff = server => !!server && server.sudo === false && server.user !== "root";

export function needsSudo(server, x) {
  if (!sudoOff(server)) return false;
  if (x.root != null) return !!x.root;
  if (x.sudo) return true;
  if (x.kind === "site.renew") return x.c !== "acme.sh";
  return ROOT.has(x.kind);
}
