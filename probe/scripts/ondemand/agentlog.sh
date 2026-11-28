op=${1:-}
agent=${2:-}
dir=${3:-}
id=${4:-}
cap=2097152
case $id in
  *[!A-Za-z0-9._:-]*|[!A-Za-z0-9]*) exit 0 ;;
esac
case $dir in
  "~") dir=$HOME ;;
  "~/"*) dir=$HOME/${dir#"~/"} ;;
esac
mtime() { stat -c %Y "$1" 2>/dev/null || stat -f %m "$1" 2>/dev/null || echo 0; }
emit() {
  printf '@@record %s\n' "$(wc -c < "$1" | tr -d ' ')"
  tail -c "$cap" "$1"
}
here() { (cd -- "$dir" 2>/dev/null && pwd -P); }
claude_read() {
  base=${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects
  for f in "$base"/*/"$id".jsonl; do
    if [ -f "$f" ] && [ -r "$f" ]; then
      printf '@@record 0\n'
      grep -E '"type":"(user|assistant)"' "$f" 2>/dev/null | sed 's/"signature":"[A-Za-z0-9+\/=_-]*"/"signature":""/g' | tail -c "$cap"
      return
    fi
  done
  printf '@@none\n'
}
claude_list() {
  abs=$(here) || return
  [ -n "$abs" ] || return
  d=${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects/$(printf '%s' "$abs" | sed 's/[^A-Za-z0-9]/-/g')
  [ -d "$d" ] || return
  ls -t "$d" 2>/dev/null | grep '\.jsonl$' | head -n 20 | while IFS= read -r n; do
    f=$d/$n
    [ -f "$f" ] || continue
    printf '@@item %s %s\n' "${n%.jsonl}" "$(mtime "$f")"
    grep '"type":"user"' "$f" 2>/dev/null | grep -v '"tool_result"' | grep -v '"isMeta":true' | grep -v '"isCompactSummary":true' | grep -v '"content":"<' | head -n 1 | head -c 4096
    printf '\n'
  done
}
codex_read() {
  base=${CODEX_HOME:-$HOME/.codex}/sessions
  f=$(find "$base" -type f -name "rollout-*-$id.jsonl" 2>/dev/null | head -n 1)
  if [ -n "$f" ] && [ -r "$f" ]; then emit "$f"; return; fi
  z=$(find "$base" -type f -name "rollout-*-$id.jsonl.zst" 2>/dev/null | head -n 1)
  if [ -n "$z" ] && [ -r "$z" ] && command -v zstd >/dev/null 2>&1; then
    printf '@@record %s\n' "$(zstd -dcq -- "$z" | wc -c | tr -d ' ')"
    zstd -dcq -- "$z" | tail -c "$cap"
    return
  fi
  printf '@@none\n'
}
codex_list() {
  abs=$(here) || return
  [ -n "$abs" ] || return
  base=${CODEX_HOME:-$HOME/.codex}/sessions
  [ -d "$base" ] || return
  k=0
  find "$base" -type f -name 'rollout-*.jsonl' 2>/dev/null | sort -r | head -n 200 | while IFS= read -r f; do
    [ "$k" -lt 20 ] || break
    head -c 8192 "$f" 2>/dev/null | head -n 1 | grep -qF "\"cwd\":\"$abs\"" || continue
    n=${f##*/}
    n=${n%.jsonl}
    printf '@@item %s %s\n' "${n#rollout-????-??-??T??-??-??-}" "$(mtime "$f")"
    t=$(grep '"type":"user_message"' "$f" 2>/dev/null | head -n 1 | head -c 4096)
    [ -n "$t" ] || t=$(grep '"role":"user"' "$f" 2>/dev/null | grep -v '"text":"<[^"]*"}\]' | head -n 1 | head -c 16384)
    printf '%s\n' "$t"
    k=$((k + 1))
  done
}
case "$agent:$op" in
  claude:read) [ -n "$id" ] && claude_read ;;
  claude:list) claude_list ;;
  codex:read) [ -n "$id" ] && codex_read ;;
  codex:list) codex_list ;;
esac
exit 0
