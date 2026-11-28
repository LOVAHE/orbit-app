sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
LC_ALL=C
export LC_ALL
unset LANGUAGE
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
if [ -r /etc/ssh/sshd_config ]; then
  sec "sec.sshd"
  while IFS= read -r line || [ -n "$line" ]; do
    set -f
    set -- $line
    set +f
    case "${1:-}" in
      [Ii][Nn][Cc][Ll][Uu][Dd][Ee])
        shift
        for g in "$@"; do
          case "$g" in /*) ;; *) g="/etc/ssh/$g" ;; esac
          for x in $g; do
            [ -f "$x" ] && [ -r "$x" ] && cat "$x" 2>/dev/null && printf '\n'
          done
        done
        ;;
      *) printf '%s\n' "$line" ;;
    esac
  done < /etc/ssh/sshd_config
else
  err "sec.sshd" "unreadable"
fi
TMO=$(command -v timeout 2>/dev/null || true)
MGR= UPD= AUTO= RB=
tmo() { if [ -n "$TMO" ]; then "$TMO" 120 "$@"; else "$@"; fi; }
newest() { for f in "$@"; do [ -e "$f" ] && { stat -c %Y "$f" 2>/dev/null || date -r "$f" +%s 2>/dev/null; }; done | sort -n | tail -n 1; }
have() { command -v "$1" >/dev/null 2>&1; }
shebang() { sed -n '1s/^#![[:space:]]*//p' "$(command -v "$1")" 2>/dev/null | cut -d' ' -f1; }
enabled() {
  have systemctl || return 1
  for u in "$@"; do
    case "$(systemctl is-enabled "$u" 2>/dev/null)" in enabled|enabled-runtime) return 0 ;; esac
  done
  return 1
}
auto_rpm() {
  have systemctl || return 0
  conf=$1; shift; inst=$1; shift
  if enabled $inst; then AUTO=1
  elif enabled "$@" && grep -qsiE '^[[:space:]]*apply_updates[[:space:]]*=[[:space:]]*(yes|true|1|on)' $conf; then AUTO=1
  else AUTO=0; fi
}
rpm_kernel() {
  k=$(rpm -q --qf '%{INSTALLTIME} %{VERSION}-%{RELEASE}.%{ARCH}\n' kernel-core kernel kernel-uek-core kernel-uek 2>/dev/null | grep '^[0-9]' | sort -n | tail -n 1 | cut -d' ' -f2)
  [ -n "$k" ] && [ "$k" != "$(uname -r 2>/dev/null)" ] && RB=1
}
mods_gone() {
  r=$(uname -r 2>/dev/null)
  [ -n "$r" ] && [ ! -d "/usr/lib/modules/$r" ] && [ ! -d "/lib/modules/$r" ] && RB=1
}
DNF_PY='import os, sys
try:
    import dnf, dnf.yum.misc, dnf.sack
except Exception:
    print("@@err sec.updates unsupported"); sys.exit(0)
dnf.yum.misc.getCacheDir = lambda: dnf.const.SYSTEM_CACHEDIR
dnf.const.LOG_HAWKEY = "null"
try:
    b = dnf.Base()
    c = b.conf
    try:
        c.read()
    except Exception:
        pass
    try:
        c.substitutions.update_from_etc("/")
    except Exception:
        pass
    c.cachedir = c.system_cachedir
    c.logdir = "/dev"
    c.cacheonly = True
    b.read_all_repos()
    b._sack = dnf.sack._build_sack(b)
    b._sack.load_system_repo(build_cache=False)
    n = 0
    for r in list(b.repos.iter_enabled()):
        try:
            r._repo.setSyncStrategy(dnf.repo.SYNC_ONLY_CACHE)
            r.load()
            b._sack.load_repo(r._repo, build_cache=False, load_updateinfo=True)
            n += 1
        except Exception:
            r.disable()
    if not n:
        print("@@err sec.updates " + ("no_metadata" if os.access(c.cachedir, os.R_OK | os.X_OK) else "needs_root")); sys.exit(0)
    try:
        b._setup_excludes_includes()
    except Exception:
        pass
    q = b.sack.query()
    inst = {}
    for p in q.installed():
        inst[(p.name, p.arch)] = p.evr
        inst.setdefault(p.name, p.evr)
    up = q.upgrades().latest()
    sec = set(str(p) for p in up.filter(advisory_type="security"))
    out = ["%s %s -> %s%s" % (p.name, inst.get((p.name, p.arch), inst.get(p.name, "")), p.evr, " [security]" if str(p) in sec else "") for p in up]
except Exception:
    print("@@err sec.updates failed"); sys.exit(0)
print("@@sec sec.updates")
for l in sorted(set(out)):
    print(l)'
YUM_PY='import os, sys, gzip
try:
    import yum
    from xml.etree.cElementTree import iterparse
except Exception:
    print("@@err sec.updates unsupported"); sys.exit(0)
def evr(e, v, r):
    return (e and e != "0" and e + ":" or "") + v + "-" + r
try:
    yb = yum.YumBase()
    yb.preconf.init_plugins = False
    yb.preconf.debuglevel = 0
    yb.preconf.errorlevel = 0
    yb.conf.cache = 1
    yb.repos.setCache(1)
    n = 0
    sec = set()
    for r in yb.repos.listEnabled():
        try:
            r.cache = 1
            yb.repos.populateSack(which=[r.id], mdtype="metadata", cacheonly=1)
            n += 1
        except Exception:
            r.disable()
            continue
        try:
            p = r.retrieveMD("updateinfo")
            f = p.endswith(".gz") and gzip.open(p) or open(p)
            for ev, el in iterparse(f):
                if el.tag == "update":
                    if el.get("type") == "security":
                        for pk in el.iter("package"):
                            sec.add((pk.get("name"), pk.get("epoch") or "0", pk.get("version"), pk.get("release")))
                    el.clear()
        except Exception:
            pass
    if not n:
        print("@@err sec.updates " + (os.access(yb.conf.cachedir, os.R_OK | os.X_OK) and "no_metadata" or "needs_root")); sys.exit(0)
    out = []
    for new, old in yb.up.getUpdatesTuples():
        nm, a, e, v, r = new
        s = (nm, e or "0", v, r) in sec and " [security]" or ""
        out.append("%s %s -> %s%s" % (nm, evr(*old[2:]), evr(e, v, r), s))
except Exception:
    print("@@err sec.updates failed"); sys.exit(0)
print("@@sec sec.updates")
for l in sorted(set(out)):
    print(l)'
ZYPP_AWK='function vc(a, b,  x, y) {
  while (a != "" || b != "") {
    sub(/^[^A-Za-z0-9~^]+/, "", a); sub(/^[^A-Za-z0-9~^]+/, "", b)
    x = substr(a, 1, 1); y = substr(b, 1, 1)
    if (x == "~" || y == "~") { if (x != "~") return 1; if (y != "~") return -1; a = substr(a, 2); b = substr(b, 2); continue }
    if (x == "^" || y == "^") { if (a == "") return -1; if (b == "") return 1; if (x != "^") return 1; if (y != "^") return -1; a = substr(a, 2); b = substr(b, 2); continue }
    if (a == "" || b == "") break
    if (x ~ /[0-9]/) {
      if (y !~ /[0-9]/) return 1
      match(a, /^[0-9]+/); x = substr(a, 1, RLENGTH); a = substr(a, RLENGTH + 1)
      match(b, /^[0-9]+/); y = substr(b, 1, RLENGTH); b = substr(b, RLENGTH + 1)
      sub(/^0+/, "", x); sub(/^0+/, "", y)
      if (length(x) != length(y)) return length(x) > length(y) ? 1 : -1
    } else {
      if (y ~ /[0-9]/) return -1
      match(a, /^[A-Za-z]+/); x = substr(a, 1, RLENGTH); a = substr(a, RLENGTH + 1)
      match(b, /^[A-Za-z]+/); y = substr(b, 1, RLENGTH); b = substr(b, RLENGTH + 1)
    }
    if (x != y) return x > y ? 1 : -1
  }
  if (a == "" && b == "") return 0
  return a == "" ? -1 : 1
}
function newer(e1, v1, r1, e2, v2, r2) {
  if (e1 + 0 != e2 + 0) return e1 + 0 > e2 + 0
  if (vc(v1, v2)) return vc(v1, v2) > 0
  return vc(r1, r2) > 0
}
function attr(k) { return match($0, " " k "=\"[^\"]*\"") ? substr($0, RSTART + length(k) + 3, RLENGTH - length(k) - 4) : "" }
function evr(e, v, r) { return (e != "" && e != "0" ? e ":" : "") v "-" r }
$0 == "@@P" { m = "P"; next }
$0 == "@@U" { m = "U"; next }
m == "" { e = $3 == "(none)" ? 0 : $3; k = $1 SUBSEP $2; if (!(k in iv) || newer(e, $4, $5, ie[k], iv[k], ir[k])) { ie[k] = e; iv[k] = $4; ir[k] = $5 }; ia[$1] = ia[$1] " " $2; next }
m == "P" && /<name>/ { n = $0; sub(/.*<name>/, "", n); sub(/<\/name>.*/, "", n); next }
m == "P" && /<arch>/ { a = $0; sub(/.*<arch>/, "", a); sub(/<\/arch>.*/, "", a); next }
m == "P" && /<version / {
  if (!(n in ia) || a == "src" || a == "nosrc") next
  k = n SUBSEP a
  if (!(k in iv)) {
    split(substr(ia[n], 2), t, " "); k = ""
    for (i in t) if (a == "noarch" || t[i] == "noarch") k = n SUBSEP t[i]
    if (k == "") next
  }
  e = attr("epoch"); v = attr("ver"); r = attr("rel")
  if (!newer(e, v, r, ie[k], iv[k], ir[k])) next
  if (!(k in cv) || newer(e, v, r, ce[k], cv[k], cr[k])) { ce[k] = e; cv[k] = v; cr[k] = r }
  next
}
m == "U" && /<update / { s = index($0, "type=\"security\"") > 0; next }
m == "U" && s && /<package / { e = attr("epoch"); S[attr("name") SUBSEP (e == "" ? 0 : e) SUBSEP attr("version") SUBSEP attr("release")] = 1 }
END {
  for (k in cv) {
    split(k, t, SUBSEP)
    print t[1] " " evr(ie[k], iv[k], ir[k]) " -> " evr(ce[k], cv[k], cr[k]) ((t[1] SUBSEP (ce[k] == "" ? 0 : ce[k]) SUBSEP cv[k] SUBSEP cr[k]) in S ? " [security]" : "")
  }
}'
unpack() {
  case "$1" in
    *.gz) have gzip && gzip -dc "$1" ;;
    *.zst) have zstd && zstd -dcq "$1" ;;
    *.xz) have xz && xz -dc "$1" ;;
    *.bz2) have bzip2 && bzip2 -dc "$1" ;;
    *) cat "$1" ;;
  esac 2>/dev/null
}
zypp_feed() {
  rpm -qa --qf '%{NAME} %{ARCH} %{EPOCH} %{VERSION} %{RELEASE}\n' 2>/dev/null
  for a in $(sed -n 's/^[[:space:]]*\[\(.*\)\][[:space:]]*$/@\1/p; s/^[[:space:]]*enabled[[:space:]]*=[[:space:]]*1[[:space:]]*$/+/p' /etc/zypp/repos.d/*.repo 2>/dev/null | awk '/^@/ { a = substr($0, 2) } $0 == "+" { print a }'); do
    for f in "/var/cache/zypp/raw/$a/repodata/"*-primary.xml*; do [ -r "$f" ] && printf '\n@@P\n' && unpack "$f" | grep -E '<name>|<arch>|<version '; done
    for f in "/var/cache/zypp/raw/$a/repodata/"*-updateinfo.xml*; do [ -r "$f" ] && printf '\n@@U\n' && unpack "$f" | grep -E '<update |<package '; done
  done
}
need_meta() {
  [ -n "$UPD" ] && return 0
  if [ -n "$1" ] && [ -d "$1" ] && { ! [ -r "$1" ] || ! [ -x "$1" ]; }; then err "sec.updates" "needs_root"; else err "sec.updates" "no_metadata"; fi
  return 1
}
updates() {
  if have dnf5; then
    MGR=dnf5
    UPD=$(newest /var/cache/libdnf5/*/repodata/repomd.xml)
    auto_rpm "/etc/dnf/dnf5-plugins/automatic.conf /etc/dnf/automatic.conf" "dnf5-automatic-install.timer dnf-automatic-install.timer" dnf5-automatic.timer dnf-automatic.timer
    rpm_kernel
    need_meta /var/cache/libdnf5 || return
    D="dnf5 -C -q --setopt=cachedir=/var/cache/libdnf5 --setopt=system_cachedir=/var/cache/libdnf5 --setopt=logdir=/proc"
    out=$(tmo $D check-upgrade 2>/dev/null); rc=$?
    case $rc in 0|100) ;; *) err "sec.updates" "failed"; return ;; esac
    sec "sec.updates"
    printf '%s\n' "$out"
    sec "sec.updinfo"
    tmo $D check-upgrade --security 2>/dev/null
    sec "sec.installed"
    rpm -qa --qf '%{NAME}.%{ARCH} %|EPOCH?{%{EPOCH}:}|%{VERSION}-%{RELEASE}\n' 2>/dev/null
  elif have tdnf; then
    MGR=tdnf
    UPD=$(newest /var/cache/tdnf/*/lastrefresh /var/cache/tdnf/*/repodata/repomd.xml)
    auto_rpm /etc/tdnf/automatic.conf tdnf-automatic-install.timer tdnf-automatic.timer
    need_meta /var/cache/tdnf || return
    out=$(tmo tdnf -j -C check-update 2>/dev/null)
    case "$out" in "["*) ;; *) err "sec.updates" "failed"; return ;; esac
    sec "sec.updates"
    printf '%s\n' "$out"
    sec "sec.updinfo"
    tmo tdnf -j -C updateinfo --list --security 2>/dev/null
    printf '\n'
    sec "sec.installed"
    tmo tdnf -j -C list installed 2>/dev/null
    printf '\n'
  elif have dnf || have yum; then
    if have dnf; then
      MGR=dnf
      UPD=$(newest /var/cache/dnf/*/repodata/repomd.xml)
      auto_rpm /etc/dnf/automatic.conf dnf-automatic-install.timer dnf-automatic.timer
      PY=$(shebang dnf); CODE=$DNF_PY; C=/var/cache/dnf
    else
      MGR=yum
      UPD=$(newest /var/cache/yum/*/*/*/cachecookie /var/cache/yum/*/cachecookie)
      auto_rpm /etc/yum/yum-cron.conf "" yum-cron.service
      PY=$(shebang yum); CODE=$YUM_PY; C=/var/cache/yum
    fi
    rpm_kernel
    need_meta "$C" || return
    case "$PY" in /*python*) [ -x "$PY" ] || PY= ;; *) PY= ;; esac
    if [ -z "$PY" ]; then err "sec.updates" "missing_tool"; return; fi
    PYTHONDONTWRITEBYTECODE=1 tmo "$PY" -B -c "$CODE" 2>/dev/null || err "sec.updates" "failed"
  elif have zypper; then
    MGR=zypper
    UPD=$(newest /var/cache/zypp/raw/*/repodata/repomd.xml)
    if enabled transactional-update.timer os-update.timer; then AUTO=1; elif have systemctl; then AUTO=0; fi
    need_meta /var/cache/zypp/raw || return
    if ! have awk || ! have rpm; then err "sec.updates" "missing_tool"; return; fi
    out=$(zypp_feed | LC_ALL=C tmo awk "$ZYPP_AWK")
    sec "sec.updates"
    printf '%s\n' "$out"
  elif have pacman; then
    MGR=pacman
    UPD=$(newest /var/lib/pacman/sync/*.db)
    [ -n "$UPD" ] && UPD=$(newest /var/lib/pacman/sync/*.db /var/lib/pacman/sync)
    [ -n "$(pacman -Qq linux linux-lts linux-zen linux-hardened 2>/dev/null)" ] && mods_gone
    need_meta /var/lib/pacman/sync || return
    sec "sec.updates"
    tmo pacman -Qu 2>/dev/null
  elif have apk; then
    MGR=apk
    UPD=$(newest /var/cache/apk/APKINDEX.*.tar.gz /etc/apk/cache/APKINDEX.*.tar.gz)
    [ -n "$(apk --no-network info -e linux-lts linux-virt linux-edge linux-stable 2>/dev/null)" ] && mods_gone
    need_meta /var/cache/apk || return
    sec "sec.updates"
    tmo apk --no-network version -l '<' 2>/dev/null
  elif have xbps-install; then
    MGR=xbps
    UPD=$(newest /var/db/xbps/*/*-repodata)
    need_meta /var/db/xbps || return
    sec "sec.updates"
    tmo xbps-install -nu 2>/dev/null
    sec "sec.installed"
    tmo xbps-query -l 2>/dev/null | cut -d" " -f2
  elif have emerge; then
    MGR=emerge
    UPD=$(newest /var/db/repos/*/metadata/timestamp.chk /usr/portage/metadata/timestamp.chk)
    need_meta || return
    EM= PY=
    for f in /usr/lib/python-exec/python*/emerge "$(command -v emerge)"; do
      [ -r "$f" ] || continue
      PY=$(sed -n '1s/^#![[:space:]]*//p' "$f" 2>/dev/null | cut -d' ' -f1)
      case "$PY" in /*python*) [ -x "$PY" ] && { EM=$f; break; } ;; esac
    done
    if [ -z "$EM" ]; then err "sec.updates" "missing_tool"; return; fi
    out=$(TMPDIR=/proc/orbit PORTAGE_TMPDIR=/proc/orbit PYTHONDONTWRITEBYTECODE=1 tmo "$PY" -B -c 'import sys, tempfile, runpy; tempfile.tempdir = "/proc/orbit"; p = sys.argv[1]; sys.argv = ["emerge"] + sys.argv[2:]; runpy.run_path(p, run_name="__main__")' "$EM" --pretend --update --deep --newuse --quiet --color=n --nospinner @world 2>/dev/null </dev/null) || { err "sec.updates" "failed"; return; }
    sec "sec.updates"
    printf '%s\n' "$out"
  elif have opkg; then
    MGR=opkg
    UPD=$(newest /var/opkg-lists/* /var/lib/opkg/lists/*)
    need_meta || return
    sec "sec.updates"
    { cat /usr/lib/opkg/status /var/lib/opkg/status 2>/dev/null; printf '\n@@L\n'; for f in /var/opkg-lists/* /var/lib/opkg/lists/*; do case "$f" in *.sig) continue ;; esac; [ -f "$f" ] || continue; if gzip -t "$f" 2>/dev/null; then gzip -dc "$f"; else cat "$f"; fi; done 2>/dev/null; } | awk '$0 == "@@L" { l = 1; next } /^Package:/ { p = $2; next } /^Version:/ { if (!l) i[p] = $2; else if ((p in i) && i[p] != $2) print p " " i[p] " -> " $2 }' 2>/dev/null
  elif have swupd; then
    MGR=swupd
    if enabled swupd-update.timer; then AUTO=1; elif have systemctl; then AUTO=0; fi
    err "sec.updates" "needs_network"
  else
    err "sec.updates" "absent"
  fi
}
if command -v apt >/dev/null 2>&1; then
  sec "sec.apt"
  apt list --upgradable 2>/dev/null | head -n 2000 || true
else
  err "sec.apt" "absent"
  updates
fi
sec "sec.meta"
if [ "$(id -u 2>/dev/null)" = 0 ]; then printf 'elevate=root\n'; elif have sudo; then printf 'elevate=sudo\n'; elif have doas; then printf 'elevate=doas\n'; else printf 'elevate=none\n'; fi
[ -d /run/systemd/system ] && printf 'init=systemd\n'
if [ ! -d /run/systemd/system ] && (PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"; ! command -v shutdown >/dev/null 2>&1 && command -v reboot >/dev/null 2>&1); then printf 'init=reboot\n'; fi
if [ -f /var/run/reboot-required ] || [ -f /run/reboot-needed ] || [ -n "$RB" ]; then printf 'reboot=1\n'; else printf 'reboot=0\n'; fi
if [ -n "$MGR" ]; then
  printf 'manager=%s\napt_updated=%s\n' "$MGR" "$UPD"
  [ -n "$AUTO" ] && printf 'auto=%s\n' "$AUTO"
else
  s=$(stat -c %Y /var/lib/apt/periodic/update-success-stamp 2>/dev/null || stat -c %Y /var/lib/apt/lists 2>/dev/null || true)
  printf 'apt_updated=%s\n' "$s"
  command -v apt >/dev/null 2>&1 && printf 'manager=apt\n'
  if grep -hs 'Unattended-Upgrade' /etc/apt/apt.conf.d/* 2>/dev/null | grep -v '^[[:space:]]*//' | grep -q '"1"'; then
    printf 'auto=1\n'
  elif command -v apt >/dev/null 2>&1; then
    printf 'auto=0\n'
  fi
fi
if command -v systemctl >/dev/null 2>&1; then
  printf 'fail2ban=%s\n' "$(systemctl is-active fail2ban 2>/dev/null || true)"
fi
printf '@@end\n'
