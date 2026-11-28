P="${1:-}"
S="${2:-}"
case "$P" in e) P=0..3 ;; w) P=4..4 ;; i) P=5..7 ;; *) P="" ;; esac
ST=
SV=
case "$S" in
  u:?*) ST=u SV="${S#u:}" ;;
  t:?*) ST=t SV="${S#t:}" ;;
esac
case "$SV" in -*) ST= SV= ;; esac
T="${3:-}"
case "$T" in ''|*[!0-9a-f]*) printf '@@err logs token\n'; exit 0 ;; esac
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
TMO=$(command -v timeout 2>/dev/null || true)
if [ -n "$TMO" ] && ! "$TMO" 5 true >/dev/null 2>&1; then
  TMO=""
fi
z=$(date +%z 2>/dev/null || true)
case "$z" in [+-][0-9][0-9][0-9][0-9]) ;; *) z="" ;; esac
set --
[ -n "$TMO" ] && set -- "$TMO" 900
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
  printf '@@follow %s journal %s %s\n' "$T" "$$" "$z"
  set -- "$@" journalctl --no-pager -f -n 0 -o json --output-fields=MESSAGE,PRIORITY,_SYSTEMD_UNIT,SYSLOG_IDENTIFIER,_PID
  [ -n "$P" ] && set -- "$@" -p "$P"
  [ -n "$ST" ] && set -- "$@" "-$ST" "$SV"
  exec "$@" 2>/dev/null
fi
if command -v logread >/dev/null 2>&1; then
  if [ -n "$TMO" ]; then
    one=$("$TMO" 10 logread 2>/dev/null | tail -n 1)
  else
    one=$(logread 2>/dev/null | tail -n 1)
  fi
  if [ -n "$one" ]; then
    printf '@@follow %s text %s %s\n' "$T" "$$" "$z"
    exec "$@" logread -f 2>/dev/null
  fi
fi
for f in /var/log/syslog /var/log/messages /var/log/socklog/everything/current; do
  if [ -r "$f" ] && [ -f "$f" ]; then
    printf '@@follow %s text %s %s\n' "$T" "$$" "$z"
    exec "$@" tail -n 0 -F "$f" 2>/dev/null
  fi
done
printf '@@err logs absent\n'
