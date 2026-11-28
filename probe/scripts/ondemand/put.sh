f=$1
off=$2
dst=$3
[ -n "$dst" ] || umask 077
mine() { [ -f "$f" ] && [ ! -L "$f" ] && [ -O "$f" ]; }
if [ "$off" = 0 ]; then
  [ -L "$f" ] && exit 4
  rm -f -- "$f" 2>/dev/null
  ( set -C; : > "$f" ) 2>/dev/null || exit 4
  cur=0
else
  if [ -e "$f" ] || [ -L "$f" ]; then
    mine || exit 4
  fi
  cur=$(stat -c %s -- "$f" 2>/dev/null) || cur=0
fi
if [ "$cur" -gt "$off" ]; then
  dd if=/dev/null of="$f" bs=1 seek="$off" 2>/dev/null || exit 4
elif [ "$cur" -lt "$off" ]; then
  cat > /dev/null
  echo "SIZE $cur"
  exit 0
fi
mine || exit 4
cat >> "$f" || exit 4
now=$(stat -c %s -- "$f" 2>/dev/null) || exit 4
if [ -n "$dst" ] && [ "$now" = "$4" ]; then
  mv -f -- "$f" "$dst" || exit 5
fi
echo "SIZE $now"
