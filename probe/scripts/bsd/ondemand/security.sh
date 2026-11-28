sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
LC_ALL=C
export LC_ALL
unset LANGUAGE
TMO=$(command -v timeout 2>/dev/null || true)
lim() {
  if [ -n "$TMO" ]; then
    "$TMO" 20 "$@"
  else
    "$@"
  fi
}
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
PKG=/usr/local/sbin/pkg
if [ -x "$PKG" ]; then
  if list=$(lim "$PKG" version -vRUL= 2>/dev/null </dev/null); then
    sec "sec.apt"
    vul=""
    [ -r /var/db/pkg/vuln.xml ] && vul=$(lim "$PKG" audit -q 2>/dev/null </dev/null || true)
    arch=$(uname -m 2>/dev/null || true)
    printf '%s\n' "$list" | awk -v vul=" $(printf '%s' "$vul" | tr '\n' ' ') " -v arch="$arch" '
      $2 == "<" {
        full = $1
        nm = full; sub(/-[^-]*$/, "", nm)
        old = substr(full, length(nm) + 2)
        new = $0; sub(/.*remote has /, "", new); sub(/\).*/, "", new)
        suite = (index(vul, " " full " ") > 0) ? "freebsd-security" : "freebsd"
        printf "%s/%s %s %s [upgradable from: %s]\n", nm, suite, new, arch, old
      }' | head -n 2000
  else
    ok=0
    for d in /var/db/pkg/repos/*/; do
      [ -r "$d" ] && [ -x "$d" ] && ok=1
    done
    if [ "$ok" -eq 1 ]; then err "sec.updates" "failed"; else err "sec.updates" "needs_root"; fi
  fi
else
  err "sec.updates" "absent"
fi
sec "sec.meta"
printf 'manager=pkg\n'
if [ "$(id -u 2>/dev/null)" = 0 ]; then printf 'elevate=root\n'; elif command -v sudo >/dev/null 2>&1; then printf 'elevate=sudo\n'; elif command -v doas >/dev/null 2>&1; then printf 'elevate=doas\n'; else printf 'elevate=none\n'; fi
rk=$(sysctl -n kern.osrelease 2>/dev/null || true)
ik=$(freebsd-version -k 2>/dev/null || true)
if [ -n "$ik" ] && [ -n "$rk" ] && [ "$ik" != "$rk" ]; then printf 'reboot=1\n'; else printf 'reboot=0\n'; fi
s=""
for f in /var/db/pkg/repos/*/db /var/db/pkg/repo-*.sqlite; do
  [ -e "$f" ] || continue
  t=$(stat -f %m "$f" 2>/dev/null || true)
  case "$t" in ''|*[!0-9]*) continue ;; esac
  [ -z "$s" ] || [ "$t" -gt "$s" ] && s="$t"
done
printf 'apt_updated=%s\n' "$s"
printf '@@end\n'
