sec() { printf '@@sec %s\n' "$1"; }
TMO=$(command -v timeout 2>/dev/null || true)
if [ -n "$TMO" ] && ! "$TMO" 5 true >/dev/null 2>&1; then
  TMO=""
fi
lim() {
  if [ -n "$TMO" ]; then
    "$TMO" 5 "$@"
  else
    "$@"
  fi
}
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
LP=""
if [ -n "${SHELL:-}" ] && [ -x "$SHELL" ]; then
  case "${SHELL##*/}" in
    tcsh|csh) LP=$(printf 'printenv PATH\n' | lim "$SHELL" -l 2>/dev/null | tail -n 1 || true) ;;
    *) LP=$(lim "$SHELL" -lc 'printenv PATH' 2>/dev/null </dev/null | tail -n 1 || true) ;;
  esac
  case "$LP" in
    /*) ;;
    *) LP="" ;;
  esac
fi
SP="$LP:$PATH:$HOME/.local/bin:$HOME/.npm-global/bin:$HOME/.bun/bin:$HOME/.opencode/bin:$HOME/bin:/usr/local/bin"
sec "agents.mux"
for c in tmux curl; do
  if PATH="$SP" command -v "$c" >/dev/null 2>&1; then
    printf '%s=1\n' "$c"
  else
    printf '%s=0\n' "$c"
  fi
done
sec "agents"
for a in claude codex opencode agy; do
  p=$(PATH="$SP" command -v "$a" 2>/dev/null || true)
  if [ -n "$p" ] && [ -x "$p" ]; then
    printf '%s|%s|\n' "$a" "$p"
    (
      v=$(PATH="$SP" lim "$p" --version 2>/dev/null </dev/null | head -n 1 || true)
      printf '%s|%s|%s\n' "$a" "$p" "$v"
    ) &
  else
    printf '%s||\n' "$a"
  fi
done
wait
printf '@@end\n'
