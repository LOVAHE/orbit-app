sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
M="${1:-list}"
E=""
command -v podman >/dev/null 2>&1 && E=podman
if [ "$M" = "logs" ]; then
  [ -n "$E" ] || exit 127
  N="${3:-200}"
  case "$N" in ''|*[!0-9]*) N=200 ;; esac
  podman logs --tail "$N" --timestamps "$2" 2>&1 | tail -c 1048576
  exit 0
fi
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
J=""
command -v jls >/dev/null 2>&1 && J=$(jls -q jid name path ip4.addr 2>/dev/null </dev/null || true)
if [ -n "$J" ]; then
  sec "containers.engine"
  printf 'jail %s\n' "$(freebsd-version -u 2>/dev/null || uname -r 2>/dev/null)"
  sec "containers.docker"
  printf '%s\n' "$J" | awk '
    function q(s) { gsub(/\\/, "\\\\", s); gsub(/"/, "\\\"", s); return "\"" s "\"" }
    NF >= 2 { printf "{\"ID\":%s,\"Names\":%s,\"Image\":%s,\"State\":\"running\",\"Status\":%s,\"Networks\":%s}\n", q($1), q($2), q($3), q("jail " $1), q(($4 == "-" || $4 == "\"\"") ? "" : $4) }'
elif [ -n "$E" ]; then
  sec "containers.engine"
  podman version --format 'podman {{.Client.Version}}' 2>/dev/null || true
  sec "containers.podman"
  podman ps -a --format json 2>/dev/null || true
  sec "containers.podman.stats"
  podman stats --no-stream --format json 2>/dev/null || true
else
  err "containers" "absent"
fi
printf '@@end\n'
