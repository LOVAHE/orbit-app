export const LIBRARY = {
  "": [
    ["ls -la", 1], ["ls -lh", 0.8], ["cd ..", 0.9], ["cd ~", 0.6], ["df -h", 1], ["du -sh *", 0.8], ["du -sh .[!.]* *", 0.4], ["free -h", 1], ["uptime", 0.7],
    ["ps aux", 0.9], ["ps aux --sort=-%cpu | head", 0.6], ["ps aux --sort=-%mem | head", 0.6], ["top", 0.8], ["htop", 0.5], ["cat /etc/os-release", 0.6],
    ["tail -f /var/log/syslog", 0.6], ["tail -n 100", 0.6], ["less", 0.5], ["grep -rn", 0.7], ["grep -i", 0.6], ["find . -name", 0.7], ["find / -size +100M", 0.4],
    ["ss -tlnp", 0.8], ["ss -tunap", 0.5], ["ip a", 0.8], ["ip route", 0.6], ["ping -c 4", 0.6], ["whoami", 0.5], ["hostname -I", 0.5], ["uname -a", 0.6],
    ["lsblk", 0.6], ["mount | column -t", 0.4], ["chmod +x", 0.5], ["chown -R", 0.4], ["mkdir -p", 0.6], ["cp -r", 0.5], ["mv", 0.4],
    ["history", 0.5], ["clear", 0.7], ["exit", 0.6], ["sudo -i", 0.6], ["sudo su", 0.4], ["watch -n 1", 0.4], ["dmesg -T | tail", 0.5], ["env | sort", 0.3], ["which", 0.4],
  ],
  docker: [
    ["docker ps", 1], ["docker ps -a", 0.9], ["docker images", 0.8], ["docker logs -f --tail 100", 0.9], ["docker logs --tail 100", 0.7], ["docker exec -it", 0.9],
    ["docker compose up -d", 0.9], ["docker compose down", 0.7], ["docker compose ps", 0.7], ["docker compose logs -f", 0.7], ["docker compose pull", 0.6], ["docker compose restart", 0.5],
    ["docker restart", 0.7], ["docker stop", 0.6], ["docker start", 0.5], ["docker rm", 0.4], ["docker rmi", 0.4], ["docker pull", 0.6], ["docker stats --no-stream", 0.6],
    ["docker system df", 0.5], ["docker inspect", 0.5], ["docker network ls", 0.4], ["docker volume ls", 0.4], ["docker --version", 0.3],
  ],
  podman: [["podman ps", 1], ["podman ps -a", 0.8], ["podman images", 0.7], ["podman logs -f --tail 100", 0.8], ["podman exec -it", 0.8], ["podman restart", 0.6], ["podman pull", 0.5]],
  kubectl: [
    ["kubectl get pods", 1], ["kubectl get pods -A", 0.9], ["kubectl get pods -o wide", 0.6], ["kubectl get nodes", 0.8], ["kubectl get svc", 0.7], ["kubectl get deploy", 0.7],
    ["kubectl get all", 0.6], ["kubectl describe pod", 0.8], ["kubectl logs -f", 0.9], ["kubectl logs --tail 100", 0.7], ["kubectl exec -it", 0.8], ["kubectl apply -f", 0.8],
    ["kubectl delete pod", 0.5], ["kubectl rollout restart deployment", 0.6], ["kubectl rollout status deployment", 0.5], ["kubectl top pods", 0.5], ["kubectl top nodes", 0.5],
    ["kubectl get events --sort-by=.lastTimestamp", 0.5], ["kubectl config get-contexts", 0.4], ["kubectl -n kube-system get pods", 0.5],
  ],
  k3s: [["k3s kubectl get pods -A", 0.8], ["k3s kubectl get nodes", 0.7], ["k3s check-config", 0.3]],
  microk8s: [["microk8s status", 0.8], ["microk8s kubectl get pods -A", 0.8], ["microk8s enable", 0.4]],
  helm: [["helm list -A", 0.9], ["helm repo update", 0.7], ["helm upgrade --install", 0.7], ["helm uninstall", 0.4], ["helm status", 0.5]],
  systemctl: [
    ["systemctl status", 1], ["systemctl restart", 0.9], ["systemctl start", 0.7], ["systemctl stop", 0.7], ["systemctl enable --now", 0.6], ["systemctl disable --now", 0.4],
    ["systemctl daemon-reload", 0.7], ["systemctl list-units --failed", 0.6], ["systemctl list-units --type=service", 0.5], ["systemctl list-timers", 0.5], ["systemctl --user status", 0.4],
    ["systemctl is-active", 0.3], 
  ],
  journalctl: [["journalctl -u", 0.9], ["journalctl -fu", 0.8], ["journalctl -f", 0.8], ["journalctl -xe", 0.8], ["journalctl -b -p err", 0.6], ["journalctl --since today", 0.5], ["journalctl --disk-usage", 0.5], ["journalctl --vacuum-time=7d", 0.4]],
  git: [
    ["git status", 1], ["git pull", 0.9], ["git log --oneline -n 20", 0.7], ["git diff", 0.8], ["git add -A", 0.7], ["git commit -m", 0.8], ["git push", 0.8], ["git checkout", 0.6],
    ["git switch", 0.5], ["git branch -a", 0.5], ["git stash", 0.5], ["git fetch --all", 0.5], ["git clone", 0.6], ["git remote -v", 0.4],
  ],
  apt: [["apt update", 1], ["apt upgrade", 0.9], ["apt install", 0.9], ["apt list --upgradable", 0.7], ["apt search", 0.5], ["apt remove", 0.5], ["apt autoremove", 0.5], ["apt show", 0.4]],
  "apt-get": [["apt-get update", 0.7], ["apt-get install -y", 0.7], ["apt-get upgrade -y", 0.5]],
  dnf: [["dnf check-update", 0.8], ["dnf upgrade", 0.9], ["dnf install", 0.9], ["dnf search", 0.5], ["dnf remove", 0.5], ["dnf history", 0.4]],
  yum: [["yum check-update", 0.8], ["yum update", 0.9], ["yum install", 0.9], ["yum remove", 0.5]],
  apk: [["apk update", 0.9], ["apk upgrade", 0.8], ["apk add", 0.9], ["apk del", 0.5], ["apk search", 0.4]],
  pacman: [["pacman -Syu", 1], ["pacman -S", 0.8], ["pacman -Rns", 0.5], ["pacman -Ss", 0.5], ["pacman -Qdt", 0.3]],
  zypper: [["zypper refresh", 0.8], ["zypper update", 0.9], ["zypper install", 0.8], ["zypper search", 0.4]],
  snap: [["snap list", 0.7], ["snap refresh", 0.6], ["snap install", 0.5]],
  flatpak: [["flatpak list", 0.6], ["flatpak update", 0.6]],
  nginx: [["nginx -t", 1], ["nginx -s reload", 0.8], ["nginx -T", 0.4], ["tail -f /var/log/nginx/error.log", 0.7], ["tail -f /var/log/nginx/access.log", 0.6]],
  apachectl: [["apachectl configtest", 0.8], ["apachectl graceful", 0.6]],
  caddy: [["caddy validate", 0.6], ["caddy reload", 0.6], ["caddy fmt --overwrite", 0.3]],
  zfs: [["zfs list", 1], ["zfs list -t snapshot", 0.8], ["zfs get compressratio", 0.4], ["zfs snapshot", 0.5]],
  zpool: [["zpool status", 1], ["zpool status -x", 0.7], ["zpool list", 0.8], ["zpool iostat -v 2", 0.5], ["zpool scrub", 0.5]],
  btrfs: [["btrfs filesystem usage /", 0.7], ["btrfs subvolume list /", 0.5], ["btrfs scrub status /", 0.4]],
  lvs: [["lvs", 0.7], ["vgs", 0.6], ["pvs", 0.6]],
  pct: [["pct list", 0.9], ["pct enter", 0.7], ["pct start", 0.5], ["pct stop", 0.4]],
  qm: [["qm list", 0.9], ["qm start", 0.5], ["qm shutdown", 0.4], ["qm status", 0.4]],
  crontab: [["crontab -l", 0.9], ["crontab -e", 0.8]],
  ufw: [["ufw status", 0.9], ["ufw status numbered", 0.6], ["ufw allow", 0.7], ["ufw deny", 0.4], ["ufw delete", 0.4], ["ufw reload", 0.4]],
  "firewall-cmd": [["firewall-cmd --list-all", 0.9], ["firewall-cmd --reload", 0.7], ["firewall-cmd --permanent --add-port", 0.6], ["firewall-cmd --get-active-zones", 0.4]],
  nft: [["nft list ruleset", 0.8]],
  iptables: [["iptables -L -n -v", 0.8], ["iptables -S", 0.5]],
  tmux: [["tmux ls", 0.8], ["tmux attach -t", 0.8], ["tmux new -s", 0.7]],
  screen: [["screen -ls", 0.8], ["screen -r", 0.8], ["screen -S", 0.6]],
  vim: [["vim", 0.6]],
  nvim: [["nvim", 0.5]],
  python3: [["python3 -m venv .venv", 0.5], ["python3 -m http.server", 0.4], ["python3 --version", 0.3]],
  pip: [["pip install -r requirements.txt", 0.6], ["pip list --outdated", 0.4]],
  node: [["node --version", 0.3]],
  npm: [["npm install", 0.8], ["npm run build", 0.8], ["npm run dev", 0.6], ["npm ci", 0.5], ["npm outdated", 0.4]],
  pnpm: [["pnpm install", 0.7], ["pnpm build", 0.6]],
  yarn: [["yarn install", 0.6], ["yarn build", 0.5]],
  cargo: [["cargo build --release", 0.8], ["cargo test", 0.6], ["cargo run", 0.5]],
  go: [["go build ./...", 0.6], ["go test ./...", 0.5], ["go mod tidy", 0.5]],
  make: [["make", 0.6], ["make install", 0.4]],
  rsync: [["rsync -avh --progress", 0.8], ["rsync -avz", 0.6]],
  curl: [["curl -I", 0.7], ["curl -fsSL", 0.6], ["curl -s ifconfig.me", 0.4]],
  wget: [["wget -c", 0.5]],
  ssh: [["ssh-keygen -t ed25519", 0.4]],
  tar: [["tar -xzf", 0.8], ["tar -czf", 0.7], ["tar -tf", 0.4]],
  mysql: [["mysql -u root", 0.5]],
  psql: [["psql -U postgres", 0.5]],
  "redis-cli": [["redis-cli ping", 0.6], ["redis-cli info memory", 0.4]],
  pm2: [["pm2 list", 0.9], ["pm2 logs", 0.8], ["pm2 restart", 0.7], ["pm2 monit", 0.4]],
  certbot: [["certbot renew --dry-run", 0.7], ["certbot certificates", 0.6]],
};

export function toolsFrom(snap) {
  const out = new Set();
  if (!snap) return out;
  const av = snap.availability || {};
  const has = id => av[id] && av[id].state === "available";
  if (has("containers.docker")) out.add("docker");
  if (has("containers.podman")) out.add("podman");
  if (has("storage.zfs")) out.add("zfs").add("zpool");
  if (has("storage.btrfs")) out.add("btrfs");
  if (has("storage.lvm")) out.add("lvs");
  if (has("system.journal")) out.add("journalctl");
  if (snap.services) out.add("systemctl");
  if (snap.host && snap.host.kube) out.add(snap.host.kube);
  if (snap.host && snap.host.pve_version) out.add("pct").add("qm");
  return out;
}

export function libraryFor(tools) {
  const out = [];
  for (const [tool, list] of Object.entries(LIBRARY)) if (!tool || tools.has(tool)) for (const [c, w] of list) out.push({ c, w, tool });
  return out;
}
