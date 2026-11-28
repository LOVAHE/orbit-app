sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
sy() { sysctl -n "$@" 2>/dev/null || true; }

ts=$(date +%s 2>/dev/null || printf '0')
printf '@@frame %s\n' "$ts"

sec "uname"
uname -srm 2>/dev/null || true

sec "hostname"
hostname 2>/dev/null || sy kern.hostname

sec "os.release"
if [ -r /etc/os-release ]; then
  cat /etc/os-release 2>/dev/null || true
else
  osn=$(uname -s 2>/dev/null || true)
  osv=$(freebsd-version -u 2>/dev/null || uname -r 2>/dev/null || true)
  printf 'NAME=%s\nID=%s\nVERSION_ID=%s\nPRETTY_NAME="%s %s"\n' "$osn" "$(printf '%s' "$osn" | tr 'A-Z' 'a-z')" "${osv%%-*}" "$osn" "$osv"
fi
osv=$(freebsd-version -u 2>/dev/null || true)
[ -n "$osv" ] && printf 'PRETTY_NAME="%s %s"\n' "$(uname -s 2>/dev/null)" "$osv"

ncpu=$(sy hw.ncpu)
case "$ncpu" in ''|*[!0-9]*) ncpu=1 ;; esac
sec "cpu.info"
model=$(sy hw.model)
cores=$(sy kern.smp.cores)
guest=$(sy kern.vm_guest)
i=0
while [ "$i" -lt "$ncpu" ]; do
  printf 'processor\t: %s\nmodel name\t: %s\n' "$i" "$model"
  [ -n "$cores" ] && printf 'cpu cores\t: %s\n' "$cores"
  case "$guest" in ''|none) ;; *) printf 'flags\t\t: hypervisor\n' ;; esac
  printf '\n'
  i=$((i + 1))
done

sec "tz"
if [ -r /var/db/zoneinfo ]; then
  cat /var/db/zoneinfo 2>/dev/null || true
fi
readlink /etc/localtime 2>/dev/null || true

sec "cpu.topo"
printf 'nproc=%s\n' "$ncpu"

sec "dmi"
if command -v kenv >/dev/null 2>&1; then
  for kv in sys_vendor=smbios.system.maker product_name=smbios.system.product board_vendor=smbios.planar.maker board_name=smbios.planar.product; do
    v=$(kenv -q "${kv#*=}" 2>/dev/null || true)
    [ -n "$v" ] && printf '%s=%s\n' "${kv%%=*}" "$v"
  done
fi

sec "groups"
id -un 2>/dev/null | sed 's/^/user=/' || true
id -Gn 2>/dev/null | sed 's/^/groups=/' || true

sec "commands"
for c in docker podman kubectl k3s microk8s nvidia-smi zpool zfs sensors vnstat ps sockstat smartctl nvme ipmitool dmesg jls pkg freebsd-update iostat bhyvectl; do
  p=$(command -v "$c" 2>/dev/null || true)
  if [ -n "$p" ]; then
    printf '%s=%s\n' "$c" "$p"
  fi
done

sec "zfs.version"
if command -v zpool >/dev/null 2>&1 && [ -e /dev/zfs ]; then
  zpool --version 2>/dev/null | head -n 2 || true
fi

sec "virt"
j=$(sy security.jail.jailed)
[ "$j" = "1" ] && printf 'env_container=jail\n'
printf 'cgroup_ver=0\nvm_guest=%s\n' "$guest"

sec "access"
for p in /dev/zfs /var/log/messages /var/run/dmesg.boot /dev/devstat; do
  if [ -r "$p" ]; then
    printf '%s=readable\n' "$p"
  elif [ -e "$p" ]; then
    printf '%s=denied\n' "$p"
  else
    printf '%s=absent\n' "$p"
  fi
done

printf '@@end\n'
