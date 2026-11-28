sec() { printf '@@sec %s\n' "$1"; }
N="${1:-50}"
case "$N" in ''|*[!0-9]*) N=50 ;; esac
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
sec "procs.ps"
ps -axww -r -o pid,user,pcpu,pmem,rss,etimes,comm,args 2>/dev/null </dev/null | awk -v n="$N" '$7 == "idle" && $8 == "[idle]" { next } { print; if (++c > n) exit }'
printf '@@end\n'
