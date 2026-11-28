sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
N="${1:-200}"
S="${3:-}"
C="${5:-}"
K="${6:-}"
case "$N" in ''|*[!0-9]*) N=200 ;; esac
[ "${#N}" -gt 4 ] && N=2000
case "$S" in
  u:?*) S="${S#u:}" ;;
  t:?*) S="${S#t:}" ;;
  *) S= ;;
esac
S="${S%.service}"
case "$C" in ''|*[!0-9]*) C=0 ;; esac
[ "${#C}" -gt 6 ] && C=0
[ "$K" = c ] || K=
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
page() {
  tail -n 5000 | awk -v N="$N" -v O="$C" -v V="$S" -v K="$K" '
    function src(   i, w) {
      for (i = 2; i <= 6 && i <= NF; i++) if ($i ~ /:$/) { w = $i; sub(/:$/, "", w); sub(/\[.*/, "", w); return w }
      return ""
    }
    { s = src(); n++; if (s != "") sc[s]++; if (V == "" || s == V) b[++c] = $0 }
    END {
      print "@@sec logs.text"
      hi = c - O; lo = hi - N + 1; if (lo < 1) lo = 1
      for (i = lo; i <= hi; i++) print b[i]
      print "@@sec logs.page"
      if (lo > 1) print "next " (O + hi - lo + 1)
      if (K == "c") {
        print "@@sec logs.counts"
        print "scan " n + 0
        print "match " c + 0
        for (k in sc) print "src " sc[k] " " k
      }
    }'
}
if [ -r /var/log/messages ]; then
  page < /var/log/messages 2>/dev/null || true
else
  [ -e /var/log/messages ] && err "logs.access" "needs_root"
  d=$(dmesg 2>/dev/null </dev/null || true)
  if [ -n "$d" ]; then
    printf '%s\n' "$d" | page
  else
    err "logs" "permission_denied"
  fi
fi
printf '@@end\n'
