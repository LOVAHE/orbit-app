sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
M="${1:-list}"
E=""
if command -v docker >/dev/null 2>&1; then
  E=docker
elif command -v podman >/dev/null 2>&1; then
  E=podman
fi
if [ "$M" = "logs" ]; then
  [ -n "$E" ] || exit 127
  N="${3:-200}"
  case "$N" in ''|*[!0-9]*) N=200 ;; esac
  "$E" logs --tail "$N" --timestamps "$2" 2>&1 | tail -c 1048576
  exit 0
fi
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
if [ "$E" = "docker" ]; then
  if [ -r /var/run/docker.sock ]; then
    sec "containers.engine"
    docker version --format 'docker {{.Server.Version}}' 2>/dev/null || true
    sec "containers.docker"
    docker ps -a --no-trunc --format '{{json .}}' 2>/dev/null || true
    sec "containers.docker.stats"
    docker stats --no-stream --format '{{json .}}' 2>/dev/null || true
  else
    err "containers.docker" "needs_group:docker"
  fi
elif [ "$E" = "podman" ]; then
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
