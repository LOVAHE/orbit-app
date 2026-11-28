import { shq } from "./util.js";

const LAUNCH =
  'ORBIT_RUN=$1; export ORBIT_RUN; t="${TMPDIR:-/tmp}"; p="$t/.orbit-exec-$$"; ' +
  'if (umask 077; set -C; printf "#!/bin/sh\\n" > "$p" && chmod u+x "$p") 2>/dev/null; then ' +
  'if ! "$p" 2>/dev/null; then d="$HOME/.cache/orbit-tmp"; mkdir -p "$d" 2>/dev/null && chmod 700 "$d" && TMPDIR="$d" && export TMPDIR; fi; ' +
  'rm -f "$p"; fi; ' +
  'q=$(printf "\\047"); exec "${SHELL:-sh}" -lc "sh -c ${q}eval \\"exec \\$ORBIT_RUN\\"${q}"';

export function launchCommand(path, session) {
  const run = session ? `tmux new-session -A -s ${shq(session)} env "TMPDIR=\${TMPDIR:-/tmp}" ${shq(path)}` : shq(path);
  return `sh -c ${shq(LAUNCH)} orbit ${shq(run)}`;
}

const INSTALL = 'printf "%s\\n\\n" "$1"; eval "$1"; printf "\\n"; exec "${SHELL:-sh}" -l';

export function installCommand(command) {
  return `sh -c ${shq(LAUNCH)} orbit ${shq(`sh -c ${shq(INSTALL)} orbit ${shq(command)}`)}`;
}
