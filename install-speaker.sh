#!/bin/sh
# 音箱端一键安装：在音箱里执行
#   curl -L https://gitee.com/fanao/xiaoai-agent-rs/releases/download/v0.1.0/install-speaker.sh | sh
# 从 GitHub Release 下载预编译 agent + 钩子，部署并开机自启。
# 已有配置/记忆/历史不覆盖。
set -e
BASE="https://gitee.com/fanao/xiaoai-agent-rs/releases/download/v0.1.0"
dl() { curl -L -o "$1" "$BASE/$2"; }

mkdir -p /data/xiaoai-hook /data/xiaoai-agent
echo "下载钩子..."
dl /data/xiaoai-hook/libxiaoai_ubus_hook.so libxiaoai_ubus_hook.so
dl /data/xiaoai-hook/mico_aivs_lab.hook mico_aivs_lab.hook
chmod 644 /data/xiaoai-hook/libxiaoai_ubus_hook.so
chmod 755 /data/xiaoai-hook/mico_aivs_lab.hook

echo "下载 agent..."
killall xiaoai-agent 2>/dev/null || true
sleep 1
dl /data/xiaoai-agent/xiaoai-agent.new xiaoai-agent
chmod 755 /data/xiaoai-agent/xiaoai-agent.new
mv /data/xiaoai-agent/xiaoai-agent.new /data/xiaoai-agent/xiaoai-agent
[ -f /data/xiaoai-agent/config.json ] || \
  echo '{"providers":{},"models":[],"enabled":true,"console":{"password_hash":"pbkdf2$20000$cc5425975f33ed4927ca366b80529e0c$9f06cd2d74196831c0892b14ef9dd6363f97e4d979e175e4479b5a1946d6b88d"}}' > /data/xiaoai-agent/config.json
[ -f /data/xiaoai-agent/native.json ] || dl /data/xiaoai-agent/native.json native.json
mkdir -p /data/xiaoai-agent/plugins/pc
dl /data/xiaoai-agent/plugins/pc/wol wol 2>/dev/null && chmod 755 /data/xiaoai-agent/plugins/pc/wol || true
dl /data/xiaoai-agent/plugins/pc/dbclient dbclient 2>/dev/null && chmod 755 /data/xiaoai-agent/plugins/pc/dbclient || true
chmod 600 /data/xiaoai-agent/config.json
touch /data/xiaoai-agent/memory.md /data/xiaoai-agent/history.jsonl

echo "开机自启..."
[ -f /data/init.sh.orig ] || cp /data/init.sh /data/init.sh.orig 2>/dev/null || true
dl /data/init.sh init.sh
chmod 755 /data/init.sh

echo "启动..."
mount --bind /data/xiaoai-hook/mico_aivs_lab.hook /etc/init.d/mico_aivs_lab
/etc/init.d/mico_aivs_lab restart
sleep 2
cd /data/xiaoai-agent
(./xiaoai-agent --serve >agent.log 2>&1 </dev/null &)
sleep 2
ps | grep -E 'xiaoai-agent|mico_aivs' | grep -v grep
IP=$(ip addr show wlan0 2>/dev/null | grep -o 'inet [0-9.]*' | cut -d' ' -f2)
echo "完成。控制台：http://$IP:18802 （默认密码 admin，登录后请改，再配模型）"
