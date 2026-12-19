#!/bin/sh
# 一键部署到已刷机小爱音箱（OH2P 1.62.41 补丁版，SSH 已开）
# 用法：SPEAKER_IP=192.168.1.x SSH_PASSWORD=xxx sh install.sh
# 可选：SKIP_BUILD=1 跳过编译（用现成二进制）
set -e
cd "$(dirname "$0")"
: "${SPEAKER_IP:?需要 SPEAKER_IP}"
: "${SSH_PASSWORD:?需要 SSH_PASSWORD}"
export SSHPASS="$SSH_PASSWORD"
spk() { sshpass -e ssh -o StrictHostKeyChecking=no -o HostKeyAlgorithms=+ssh-rsa "root@$SPEAKER_IP" "$@"; }
send() { sshpass -e ssh -o StrictHostKeyChecking=no -o HostKeyAlgorithms=+ssh-rsa "root@$SPEAKER_IP" "cat > $1 && chmod $2 $1"; }

if [ -z "$SKIP_BUILD" ]; then
    sh build.sh
fi
BIN=target/aarch64-unknown-linux-musl/release/xiaoai-agent
[ -f "$BIN" ] || { echo "二进制不存在，先编译"; exit 1; }

echo "== 部署钩子 =="
spk "mkdir -p /data/xiaoai-hook /data/xiaoai-agent"
send /data/xiaoai-hook/libxiaoai_ubus_hook.so 644 < speaker/ubus_hook/libxiaoai_ubus_hook.so
send /data/xiaoai-hook/mico_aivs_lab.hook 755 < speaker/deploy/mico_aivs_lab.hook

echo "== 部署 agent =="
spk "killall xiaoai-agent 2>/dev/null; sleep 1; true"
send /data/xiaoai-agent/xiaoai-agent.new 755 < "$BIN"
spk "mv /data/xiaoai-agent/xiaoai-agent.new /data/xiaoai-agent/xiaoai-agent"
# 配置不存在才写模板，不覆盖已有配置/记忆/历史
spk '[ -f /data/xiaoai-agent/config.json ] || cat > /data/xiaoai-agent/config.json' <<'JSON'
{"providers":{},"models":[],"enabled":true,"console":{"password_hash":"pbkdf2$20000$cc5425975f33ed4927ca366b80529e0c$9f06cd2d74196831c0892b14ef9dd6363f97e4d979e175e4479b5a1946d6b88d"}}
JSON
spk "chmod 600 /data/xiaoai-agent/config.json; touch /data/xiaoai-agent/memory.md /data/xiaoai-agent/history.jsonl"
spk '[ -f /data/xiaoai-agent/native.json ] || cat > /data/xiaoai-agent/native.json' < native.example.json
spk "mkdir -p /data/xiaoai-agent/plugins/pc"
[ -f plugins/pc/wol ] && send /data/xiaoai-agent/plugins/pc/wol 755 < plugins/pc/wol || true
[ -f plugins/pc/dbclient ] && send /data/xiaoai-agent/plugins/pc/dbclient 755 < plugins/pc/dbclient || true
spk '[ -f /data/xiaoai-agent/plugins/pc/plugin.json ] || cat > /data/xiaoai-agent/plugins/pc/plugin.json' < plugins/pc/plugin.json
spk '[ -f /data/xiaoai-agent/plugins/pc/pc.sh ] || cat > /data/xiaoai-agent/plugins/pc/pc.sh' < plugins/pc/pc.sh
spk "chmod 700 /data/xiaoai-agent/plugins/pc/pc.sh"

echo "== 开机自启 =="
spk "[ -f /data/init.sh.orig ] || cp /data/init.sh /data/init.sh.orig 2>/dev/null; true"
send /data/init.sh 755 < speaker/deploy/init.sh

echo "== 启动 =="
spk "mount --bind /data/xiaoai-hook/mico_aivs_lab.hook /etc/init.d/mico_aivs_lab; /etc/init.d/mico_aivs_lab restart; sleep 2; cd /data/xiaoai-agent && (./xiaoai-agent --serve >agent.log 2>&1 </dev/null &); sleep 2; ps | grep -E 'xiaoai-agent|mico_aivs' | grep -v grep"
echo "控制台：http://$SPEAKER_IP:18802 （默认密码 admin，登录后请改，再配模型）"
curl -s -m 5 "http://$SPEAKER_IP:18802/api/auth/status" || true
echo
