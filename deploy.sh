#!/bin/sh
# 部署到音箱：先停进程再覆盖二进制（运行中覆盖会写坏）
PW=$(grep -oP "SSH_PASSWORD=\K.*" /root/open-xiaoai/packages/client-patch/.env)
export SSHPASS=$PW
spk() { sshpass -e ssh -o StrictHostKeyChecking=no -o HostKeyAlgorithms=+ssh-rsa root@192.168.101.154 "$@" 2>/dev/null; }
spk "killall xiaoai-agent 2>/dev/null; sleep 1; mkdir -p /data/xiaodu"
spk "cat > /data/xiaodu/xiaoai-agent.new && chmod +x /data/xiaodu/xiaoai-agent.new && mv /data/xiaodu/xiaoai-agent.new /data/xiaodu/xiaoai-agent" < /root/xiaoai-agent-rs/target/aarch64-unknown-linux-musl/release/xiaoai-agent
spk "cd /data/xiaodu && (./xiaoai-agent --serve >agent.log 2>&1 </dev/null &); sleep 2; ps | grep xiaoai-agent | grep -v grep"
curl -s -m 5 http://192.168.101.154:18802/api/auth/status; echo
