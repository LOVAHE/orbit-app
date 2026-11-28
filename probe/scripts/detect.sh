sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
readf() {
  if [ -r "$2" ]; then
    sec "$1"
    cat "$2" 2>/dev/null || true
    printf '\n'
  elif [ -e "$2" ]; then
    err "$1" "permission_denied"
  else
    err "$1" "absent"
  fi
}

PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH

ts=$(date +%s 2>/dev/null || printf '0')
printf '@@frame %s\n' "$ts"

sec "uname"
uname -srm 2>/dev/null || true

hn=""
if [ -r /proc/sys/kernel/hostname ]; then
  { IFS= read -r hn < /proc/sys/kernel/hostname; } 2>/dev/null
fi
[ -n "$hn" ] || hn=$(uname -n 2>/dev/null || hostname 2>/dev/null || true)
if [ -n "$hn" ]; then
  sec "hostname"
  printf '%s\n' "$hn"
else
  err "hostname" "absent"
fi
if [ -r /etc/os-release ]; then
  readf "os.release" "/etc/os-release"
elif [ -r /usr/lib/os-release ]; then
  readf "os.release" "/usr/lib/os-release"
elif [ -r /etc/lsb-release ] || [ -r /etc/openwrt_release ]; then
  sec "os.release"
  cat /etc/lsb-release /etc/openwrt_release 2>/dev/null
  printf '\n'
else
  readf "os.release" "/etc/os-release"
fi
readf "cpu.info" "/proc/cpuinfo"

sec "tz"
lt=$(readlink /etc/localtime 2>/dev/null || true)
[ -n "$lt" ] && printf '%s\n' "$lt"
if [ -r /etc/timezone ]; then
  cat /etc/timezone 2>/dev/null || true
fi
case "$lt" in
  *zoneinfo/*) lt=1 ;;
  *) lt=0 ;;
esac
if [ "$lt" = 0 ] && [ ! -s /etc/timezone ]; then
  for f in /etc/sysconfig/clock /etc/conf.d/clock; do
    [ -r "$f" ] && sed -n -e 's/^[[:space:]]*ZONE=["'"'"']\{0,1\}\([^"'"'"' ]*\).*/\1/p' -e 's/^[[:space:]]*TIMEZONE=["'"'"']\{0,1\}\([^"'"'"' ]*\).*/\1/p' "$f" 2>/dev/null
  done
  if [ -r /etc/config/system ]; then
    sed -n "s/^[[:space:]]*option[[:space:]]\{1,\}zonename[[:space:]]\{1,\}['\"]\{0,1\}\([^'\" ]*\).*/\1/p" /etc/config/system 2>/dev/null
  fi
  if [ -f /etc/localtime ] && [ -r /etc/localtime ]; then
    zs=$(wc -c < /etc/localtime 2>/dev/null | tr -d ' ')
    zc=$(cksum < /etc/localtime 2>/dev/null)
    z1=""
    z2=""
    z3=""
    zu=""
    if [ -n "$zs" ] && [ -d /usr/share/zoneinfo ]; then
      for zf in $(find /usr/share/zoneinfo -type f -size "${zs}c" 2>/dev/null | head -n 200); do
        [ "$(cksum < "$zf" 2>/dev/null)" = "$zc" ] || continue
        zn=${zf#/usr/share/zoneinfo/}
        zn=${zn#posix/}
        case "$zn" in
          right/*|posixrules|localtime|Factory) ;;
          UTC|Etc/UTC) zu="$zn" ;;
          Etc/*) [ -n "$z2" ] || z2="$zn" ;;
          */*) [ -n "$z1" ] || z1="$zn" ;;
          *) [ -n "$z3" ] || z3="$zn" ;;
        esac
      done
    fi
    zn="${zu:-${z1:-${z2:-$z3}}}"
    if [ -n "$zn" ]; then
      printf 'zoneinfo/%s\n' "$zn"
    else
      case "$(tail -n 1 /etc/localtime 2>/dev/null)" in
        UTC0|GMT0|UTC|GMT) printf 'UTC\n' ;;
      esac
    fi
  elif [ ! -e /etc/localtime ]; then
    case "$(cat /etc/TZ 2>/dev/null)" in
      ''|UTC0|GMT0|UTC|GMT) printf 'UTC\n' ;;
    esac
  fi
fi

sec "cpu.topo"
for p in /sys/devices/system/cpu/possible /sys/devices/system/cpu/online; do
  if [ -r "$p" ]; then
    printf '%s=%s\n' "$p" "$(cat "$p" 2>/dev/null || true)"
  fi
done
nproc 2>/dev/null | sed 's/^/nproc=/' || true

sec "dmi"
for k in sys_vendor product_name board_vendor board_name; do
  p="/sys/class/dmi/id/$k"
  if [ -r "$p" ]; then
    printf '%s=%s\n' "$k" "$(cat "$p" 2>/dev/null || true)"
  fi
done

sec "pve"
if [ -d /etc/pve ]; then
  printf 'etc_pve=1\n'
  if command -v pveversion >/dev/null 2>&1; then
    pveversion 2>/dev/null || true
  fi
fi

sec "groups"
id -un 2>/dev/null | sed 's/^/user=/' || true
id -Gn 2>/dev/null | sed 's/^/groups=/' || true

sec "commands"
for c in docker podman kubectl k3s microk8s nvidia-smi zpool zfs systemctl timedatectl sensors vnstat ip ps ss smartctl nvme ipmitool dmesg pveversion lvs btrfs journalctl logread rc-status sv s6-svstat ubus crontab netstat; do
  p=$(command -v "$c" 2>/dev/null || true)
  if [ -n "$p" ]; then
    printf '%s=%s\n' "$c" "$p"
  fi
done

sec "zfs.version"
if command -v zpool >/dev/null 2>&1; then
  zpool --version 2>/dev/null | head -n 2 || true
fi

sec "virt"
[ -f /.dockerenv ] && printf 'dockerenv=1\n'
[ -f /run/.containerenv ] && printf 'containerenv=1\n'
[ -d /proc/vz ] && [ ! -d /proc/bc ] && printf 'openvz=1\n'
[ -n "${container:-}" ] && printf 'env_container=%s\n' "$container"
if [ -r /proc/1/cgroup ]; then
  head -n 8 /proc/1/cgroup 2>/dev/null | sed 's/^/cgroup1=/' || true
fi
if [ -r /sys/fs/cgroup/cgroup.controllers ]; then
  printf 'cgroup_ver=2\n'
else
  printf 'cgroup_ver=1\n'
fi

sec "access"
for p in /proc/stat /proc/meminfo /proc/pressure/cpu /proc/spl/kstat/zfs/arcstats /var/run/docker.sock /sys/class/powercap/intel-rapl:0/energy_uj /sys/class/hwmon /sys/class/thermal /sys/class/drm /dev/zfs; do
  if [ -r "$p" ]; then
    printf '%s=readable\n' "$p"
  elif [ -e "$p" ]; then
    printf '%s=denied\n' "$p"
  else
    printf '%s=absent\n' "$p"
  fi
done

sec "logs.meta"
for p in /var/log/journal /run/log/journal /var/log/syslog /var/log/messages /var/log/socklog/everything/current; do
  [ -e "$p" ] || continue
  if [ -r "$p" ]; then
    st=readable
  else
    st=denied
  fi
  set -- $(ls -ld "$p" 2>/dev/null)
  case "${1:-}" in
    ????r*) printf '%s|%s|%s\n' "$p" "$st" "${4:-}" ;;
    *) printf '%s|%s|\n' "$p" "$st" ;;
  esac
done
if command -v logread >/dev/null 2>&1 && [ -n "$(logread 2>/dev/null | head -n 1)" ]; then
  printf 'logread|readable|\n'
fi

printf '@@end\n'
