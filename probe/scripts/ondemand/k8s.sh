sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
M="${1:-list}"
K=""
if command -v kubectl >/dev/null 2>&1; then
  K="kubectl"
elif command -v k3s >/dev/null 2>&1; then
  K="k3s kubectl"
elif command -v microk8s >/dev/null 2>&1; then
  K="microk8s kubectl"
fi
if [ "$M" = "logs" ]; then
  [ -n "$K" ] || exit 127
  N="${4:-200}"
  case "$N" in ''|*[!0-9]*) N=200 ;; esac
  $K logs -n "$2" "$3" --tail="$N" --timestamps --all-containers=true --prefix=true --request-timeout=15s 2>&1 | tail -c 1048576
  exit 0
fi
if [ "$M" = "describe" ]; then
  [ -n "$K" ] || exit 127
  $K describe pod -n "$2" "$3" --request-timeout=15s 2>&1 | tail -c 1048576
  exit 0
fi
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
if [ -z "$K" ]; then
  err "k8s" "absent"
else
  sec "k8s.tool"
  printf '%s\n' "$K"
  sec "k8s.objects"
  { fail=$($K get nodes,pods,deployments.apps,statefulsets.apps,daemonsets.apps -A -o json --request-timeout=15s 2>&1 1>&3); } 3>&1
  printf '\n'
  if [ -n "$fail" ]; then
    sec "k8s.error"
    printf '%s\n' "$fail" | head -n 4
  fi
  sec "k8s.top.nodes"
  $K top nodes --no-headers --request-timeout=5s 2>/dev/null || true
  sec "k8s.top.pods"
  $K top pods -A --no-headers --request-timeout=5s 2>/dev/null || true
fi
printf '@@end\n'
