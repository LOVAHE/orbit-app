sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
N="${1:-200}"
L="${2:-}"
S="${3:-}"
R="${4:-}"
C="${5:-}"
K="${6:-}"
case "$N" in ''|*[!0-9]*) N=200 ;; esac
[ "${#N}" -gt 4 ] && N=2000
case "$L" in e) PV=0..3 ;; w) PV=4..4 ;; i) PV=5..7 ;; *) L= PV= ;; esac
ST=
SV=
case "$S" in
  u:?*) ST=u SV="${S#u:}" ;;
  t:?*) ST=t SV="${S#t:}" ;;
esac
case "$SV" in -*) ST= SV= ;; esac
case "$R" in 15m|1h) RA="--since=-$R" ;; today) RA="--since=today" ;; boot) RA="-b" ;; *) RA= ;; esac
CO=
CJ=
case "$C" in
  ''|_) ;;
  *[!0-9]*) case "$C" in *[!a-z0-9:.]*) ;; *) CJ=$(printf '%s' "$C" | tr ':.' '=;') ;; esac ;;
  *) [ "${#C}" -le 6 ] && CO="$C" ;;
esac
[ "$K" = c ] || K=
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
TMO=$(command -v timeout 2>/dev/null || true)
if [ -n "$TMO" ] && ! "$TMO" 5 true >/dev/null 2>&1; then
  TMO=""
fi
clock() {
  z=$(date +%z 2>/dev/null || true)
  case "$z" in
    [+-][0-9][0-9][0-9][0-9])
      sec "logs.clock"
      printf '%s\n' "$z"
      ;;
  esac
}
textpage() {
  awk -v N="$N" -v O="${CO:-0}" -v V="$SV" -v K="$K" '
    function src(   i, w) {
      for (i = 2; i <= 6 && i <= NF; i++) if ($i ~ /:$/ && $i !~ /^[a-z0-9]+\.[a-z]+:$/) { w = $i; sub(/:$/, "", w); sub(/\[.*/, "", w); return w }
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
JD=""
if command -v journalctl >/dev/null 2>&1; then
  for d in /var/log/journal /run/log/journal; do
    if [ -d "$d" ]; then
      JD="$d"
      break
    fi
  done
fi
if [ -n "$JD" ]; then
  G=$(id -nG 2>/dev/null)
  set -- $(ls -ld "$JD" 2>/dev/null)
  JG="${4:-systemd-journal}"
  case "$JG" in root|'') JG=systemd-journal ;; esac
  case " $G " in
    *" systemd-journal "*|*" adm "*|*" wheel "*|*" root "*|*" $JG "*) ;;
    *) [ "$(id -u 2>/dev/null)" = 0 ] || err "logs.access" "needs_group:$JG" ;;
  esac
  set --
  [ -n "$TMO" ] && set -- "$TMO" 20
  sec "logs.journal"
  "$@" journalctl --no-pager -o json --output-fields=MESSAGE,PRIORITY,_SYSTEMD_UNIT,SYSLOG_IDENTIFIER,_PID -r -n "$N" ${RA:+"$RA"} ${PV:+-p} ${PV:+"$PV"} ${ST:+"-$ST"} ${ST:+"$SV"} ${CJ:+"--after-cursor=$CJ"} 2>/dev/null || true
  sec "logs.page"
  printf 'want %s\n' "$N"
  if [ -n "$K" ]; then
    sec "logs.counts"
    CNT='
      {
        p = ""; id = ""; un = ""
        if (match($0, /"PRIORITY":"[0-9]"/)) p = substr($0, RSTART + 12, 1)
        if (match($0, /"SYSLOG_IDENTIFIER":"[^"]*"/)) id = substr($0, RSTART + 21, RLENGTH - 22)
        if (match($0, /"_SYSTEMD_UNIT":"[^"]*"/)) un = substr($0, RSTART + 17, RLENGTH - 18)
        c = "i"; if (p != "" && p + 0 <= 3) c = "e"; else if (p == "4") c = "w"
        s = ""; if (id != "") s = "t:" id; else if (un != "") s = "u:" un
        inl = L == "" || c == L
        n++
        if (M != "s") lv[c]++
        if (M != "o" && inl && s != "") sc[s]++
        if (M != "s" && inl) m++
      }
      END {
        if (M != "s") {
          print "scan " n + 0
          print "match " m + 0
          for (k in lv) print "level " k " " lv[k]
        }
        if (M != "o") for (k in sc) print "src " sc[k] " " k
      }'
    if [ -n "$ST" ]; then
      { "$@" journalctl --no-pager -o json --output-fields=PRIORITY,SYSLOG_IDENTIFIER,_SYSTEMD_UNIT -r -n 20000 ${RA:+"$RA"} "-$ST" "$SV" 2>/dev/null || true; } | awk -v L="$L" -v M=o "$CNT"
      { "$@" journalctl --no-pager -o json --output-fields=PRIORITY,SYSLOG_IDENTIFIER,_SYSTEMD_UNIT -r -n 20000 ${RA:+"$RA"} 2>/dev/null || true; } | awk -v L="$L" -v M=s "$CNT"
    else
      { "$@" journalctl --no-pager -o json --output-fields=PRIORITY,SYSLOG_IDENTIFIER,_SYSTEMD_UNIT -r -n 20000 ${RA:+"$RA"} 2>/dev/null || true; } | awk -v L="$L" -v M=a "$CNT"
    fi
  fi
  printf '@@end\n'
  exit 0
fi
if command -v logread >/dev/null 2>&1; then
  if [ -n "$TMO" ]; then
    out=$("$TMO" 10 logread 2>/dev/null | tail -n 5000)
  else
    out=$(logread 2>/dev/null | tail -n 5000)
  fi
  if [ -n "$out" ]; then
    clock
    printf '%s\n' "$out" | textpage
    printf '@@end\n'
    exit 0
  fi
fi
denied=""
for f in /var/log/syslog /var/log/messages /var/log/socklog/everything/current; do
  if [ -r "$f" ] && [ -f "$f" ]; then
    clock
    tail -n 5000 "$f" 2>/dev/null | textpage
    printf '@@end\n'
    exit 0
  elif [ -e "$f" ] && [ -z "$denied" ]; then
    denied="$f"
  fi
done
if [ -n "$denied" ]; then
  set -- $(ls -ld "$denied" 2>/dev/null)
  case "${1:-}:${4:-root}" in
    *:root|*:) err "logs" "needs_root" ;;
    ????r*) err "logs" "needs_group:$4" ;;
    *) err "logs" "needs_root" ;;
  esac
else
  err "logs" "absent"
fi
printf '@@end\n'
