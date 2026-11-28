g=${1:-}
case "$g" in
  ''|*[!0-9]*) exit 0 ;;
esac
[ "$g" -gt 1 ] || exit 0
sig() { kill -s "$1" -- "-$g" 2>/dev/null || kill -s "$1" "-$g" 2>/dev/null; }
sig 0 || exit 0
sig INT
n=0
while [ "$n" -lt 5 ] && sig 0; do sleep 1; n=$((n + 1)); done
sig 0 || exit 0
sig TERM
n=0
while [ "$n" -lt 5 ] && sig 0; do sleep 1; n=$((n + 1)); done
sig 0 || exit 0
sig KILL
exit 0
