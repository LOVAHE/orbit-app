sec() { printf '@@sec %s\n' "$1"; }
N="${1:-50}"
case "$N" in ''|*[!0-9]*) N=50 ;; esac
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
if ps -eo pid,user:32,pcpu,pmem,rss,etimes,ni,comm:16,args --sort=-pcpu >/dev/null 2>&1; then
  sec "procs.ps"
  ps -eo pid,user:32,pcpu,pmem,rss,etimes,ni,comm:16,args --sort=-pcpu 2>/dev/null | head -n "$((N + 1))"
else
  sec "procs.proc"
  up=""
  [ -r /proc/uptime ] && { read -r up _rest < /proc/uptime; } 2>/dev/null
  printf 'uptime=%s\n' "$up"
  awk '/^MemTotal:/{print "memtotal_kb=" $2}' /proc/meminfo 2>/dev/null || true
  for p in /proc/[0-9]*; do
    [ -r "$p/stat" ] || continue
    st=""
    { IFS= read -r st < "$p/stat"; } 2>/dev/null || continue
    uid=""
    if [ -r "$p/status" ]; then
      while read -r k v _rest; do
        if [ "$k" = "Uid:" ]; then
          uid="$v"
          break
        fi
      done < "$p/status" 2>/dev/null
    fi
    cl=$(tr '\000-\037\177' ' ' < "$p/cmdline" 2>/dev/null || true)
    printf '%s|%s|%s|%s\n' "${p##*/}" "$uid" "$st" "$cl"
  done
  sec "procs.passwd"
  cut -d: -f1,3 /etc/passwd 2>/dev/null || true
  if command -v getent >/dev/null 2>&1; then
    if command -v timeout >/dev/null 2>&1; then
      timeout 5 getent passwd 2>/dev/null | cut -d: -f1,3 || true
    else
      getent passwd 2>/dev/null | cut -d: -f1,3 || true
    fi
  fi
fi
printf '@@end\n'
