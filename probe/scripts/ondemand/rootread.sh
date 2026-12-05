PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
printf '@@frame 0\n'
have() { command -v "$1" >/dev/null 2>/dev/null; }
rd() { v=""; [ -r "$1" ] && read -r v 2>/dev/null < "$1"; [ -n "$v" ]; }
nm() {
  r=""
  while read -r l || [ -n "$l" ]; do
    case "$l" in
      [[:alnum:]/]*) printf '%s\n' "$l" ;;
      *) printf ' %s\n' "$l" ;;
    esac
    r=$l
  done
  case "$r" in
    "#@rc "[0-9]*) return "${r##* }" ;;
  esac
}
tmov=""
if have timeout; then
  if timeout 5 true 2>/dev/null; then
    tmov=1
  fi
fi
tmo() {
  if [ -n "$tmov" ]; then
    timeout 15 "$@"
  else
    "$@"
  fi
}
run() {
  s=$1
  shift
  sec "$s"
  {
    tmo "$@" 2>/dev/null </dev/null
    printf '\n#@rc %s\n' "$?"
  } | nm
}
ra() {
  for d in /sys/class/powercap/*; do
    if rd "$d/energy_uj"; then
      e=$v
      m=0
      if rd "$d/max_energy_range_uj"; then
        m=$v
      fi
      n=""
      if rd "$d/name"; then
        n=$v
      fi
      printf 'zone %s %s %s %s\n' "${d##*/}" "$e" "$m" "$n" | nm
    fi
  done
}
if [ -d /sys/class/powercap ]; then
  sec rapl
  rd /proc/uptime
  printf 'at %s\n' "${v%% *}"
  ra
  sleep 1
  rd /proc/uptime
  printf 'at %s\n' "${v%% *}"
  ra
else
  err rapl absent
fi
disks=""
rot=0
odd=0
for b in /sys/block/*; do
  dev=${b##*/}
  case "$dev" in
    nvme[0-9]n[0-9]|nvme[0-9][0-9]n[0-9]) typ=nvme ;;
    vd[a-z]|xvd[a-z]) typ=virt ;;
    hd[a-z]) typ=ata ;;
    sd[a-z]|sd[a-z][a-z]) typ=scsi ;;
    *) continue ;;
  esac
  vend=""
  if rd "$b/device/vendor"; then
    vend=$v
  fi
  model=""
  if rd "$b/device/model"; then
    model=$v
  fi
  case "$vend $model" in
    *QEMU*|*VMware*|*Msft*|*VBOX*|*Google*|*Amazon*|*Xen*|*"Virtual Disk"*) typ=virt ;;
  esac
  if [ "$typ" = scsi ]; then
    if [ "$vend" = ATA ]; then
      typ=sat
    elif [ -e "$b/device/../../../../idVendor" ]; then
      typ=unknown
    fi
  fi
  spin=0
  if [ "$typ" != virt ]; then
    if rd "$b/queue/rotational"; then
      if [ "$v" != 0 ]; then
        spin=1
        rot=1
      fi
    fi
  fi
  disks="$disks $dev:$typ:$spin"
done
slept=0
nform=3
if have smartctl; then
  sec smart.scan
  awake=""
  for x in $disks; do
    dev=${x%%:*}
    typ=${x#*:}
    spin=${typ#*:}
    typ=${typ%%:*}
    case "$typ" in
      virt) continue ;;
      unknown) sec "smart.nocheck /dev/$dev"; [ "$spin" = 0 ] || odd=1; continue ;;
    esac
    rc=1
    if [ "$nform" = 3 ]; then
      run "smart.state /dev/$dev" smartctl -n standby,7,9 -d "$typ" -i -j "/dev/$dev"
      rc=$?
      if [ "$rc" = 1 ]; then
        nform=2
      fi
    fi
    if [ "$nform" = 2 ]; then
      run "smart.state /dev/$dev" smartctl -n standby,7 -d "$typ" -i -j "/dev/$dev"
      rc=$?
    fi
    case "$rc" in
      7) slept=1 ;;
      1|9) [ "$spin" = 0 ] || odd=1 ;;
      *) awake="$awake $dev:$typ" ;;
    esac
  done
  for x in $awake; do
    dev=${x%%:*}
    typ=${x#*:}
    if [ "$nform" = 3 ]; then
      run "smart /dev/$dev" smartctl -n standby,7,9 -d "$typ" -j -H -A -i "/dev/$dev"
      rc=$?
    else
      run "smart /dev/$dev" smartctl -n standby,7 -d "$typ" -j -H -A -i "/dev/$dev"
      rc=$?
    fi
    case "$rc" in
      7) slept=1 ;;
      9) odd=1 ;;
    esac
  done
elif have nvme; then
  for d in /dev/nvme[0-9] /dev/nvme[0-9][0-9]; do
    if [ -c "$d" ]; then
      run "nvme $d" nvme smart-log "$d" -o json
    fi
  done
else
  err smart absent
fi
wait=""
if [ "$slept" = 1 ]; then
  wait=asleep
elif [ "$odd" = 1 ]; then
  wait=nocheck
elif [ "$rot" = 1 ]; then
  if have smartctl; then
    wait=""
  else
    wait=nosmart
  fi
fi
if have lvs && have vgs && have pvs; then
  if [ -n "$wait" ]; then
    err lvm "$wait"
  elif run lvm.vgs vgs --readonly --reportformat json --units b --nosuffix -o vg_name,vg_size,vg_free,pv_count,lv_count; then
    run lvm.lvs lvs --readonly --reportformat json --units b --nosuffix -o lv_name,vg_name,lv_size,lv_attr
    run lvm.pvs pvs --readonly --reportformat json --units b --nosuffix -o pv_name,vg_name,pv_size,pv_free
  else
    run lvm.vgs vgs --readonly --noheadings --separator "|" --units b --nosuffix -o vg_name,vg_size,vg_free,pv_count,lv_count
    run lvm.lvs lvs --readonly --noheadings --separator "|" --units b --nosuffix -o lv_name,vg_name,lv_size,lv_attr
    run lvm.pvs pvs --readonly --noheadings --separator "|" --units b --nosuffix -o pv_name,vg_name,pv_size,pv_free
  fi
else
  err lvm absent
fi
if have btrfs; then
  sec btrfs
  if [ -n "$wait" ]; then
    err btrfs.usage "$wait"
  fi
  seen=" "
  while read -r src mnt typ rest; do
    if [ "$typ" = btrfs ]; then
      case "$mnt$src" in
        *\\*) continue ;;
        /*) ;;
        *) continue ;;
      esac
      case "$seen" in
        *" $src "*) continue ;;
      esac
      seen="$seen$src "
      run "btrfs.stats $mnt" btrfs device stats "$mnt"
      if [ -z "$wait" ]; then
        run "btrfs.usage $mnt" btrfs filesystem usage -b "$mnt"
      fi
    fi
  done < /proc/mounts
else
  err btrfs absent
fi
printf '@@end\n'
