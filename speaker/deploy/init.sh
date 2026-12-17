#!/bin/sh

exec > /dev/null 2>&1

rm -f /tmp/xiaodu_active

if [ -f /data/xiaoai-hook/mico_aivs_lab.hook ] && [ -f /data/xiaoai-hook/libxiaodu_ubus_hook.so ]; then
    mount --bind /data/xiaoai-hook/mico_aivs_lab.hook /etc/init.d/mico_aivs_lab
    mico_pid=$(pidof mico_aivs_lab)
    if [ -z "$mico_pid" ] || ! tr '\0' '\n' < /proc/$mico_pid/environ 2>/dev/null | grep -q 'LD_PRELOAD=/data/xiaoai-hook/libxiaodu_ubus_hook.so'; then
        /etc/init.d/mico_aivs_lab restart
    fi
fi

# 等待网络
while ! ping -c 1 baidu.com > /dev/null 2>&1; do
    sleep 1
done

sleep 3

mount -o bind /data/etc/dropbear/authorized_keys /etc/dropbear/authorized_keys

# 启动 agent（崩溃自动拉起）
cd /data/xiaoai-agent
while true; do
    ./xiaoai-agent --serve >> agent.log 2>&1
    sleep 2
done
