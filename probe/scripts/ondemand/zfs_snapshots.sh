sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
if command -v zfs >/dev/null 2>&1; then
  sec "zfs.snapshots"
  zfs list -t snapshot -Hp -o name,used,creation 2>/dev/null || true
else
  err "zfs.snapshots" "absent"
fi
printf '@@end\n'
