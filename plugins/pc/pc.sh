#!/bin/sh
# pc.sh start|stop — WOL 唤醒 / SSH 关机 Windows
# 依赖同目录 wol、dbclient（新版 Dropbear 客户端，音箱自带太老）
PCIP="${PLUGIN_PC_IP:-192.168.101.16}"
PCMAC="${PLUGIN_PC_MAC:-aa:bb:cc:dd:ee:ff}"
PC_USER="${PLUGIN_PC_USER:-yourname}"
PC_PASS="${PLUGIN_PC_PASS:-yourpassword}"
cd "$(dirname "$0")"

case "$1" in
  start)
    # MAC 未填时从 ARP 表自动获取（电脑开机状态）
    case "$PCMAC" in
      ""|aa:bb:cc:dd:ee:ff)
        ping -c1 -W1 "$PCIP" >/dev/null 2>&1
        PCMAC=$(arp -n "$PCIP" 2>/dev/null | grep -oE "([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}" | head -1)
        [ -z "$PCMAC" ] && { echo "获取不到 MAC，请先开机或手动填写"; exit 1; }
        ;;
    esac
    ./wol "$PCMAC" "${PCIP%.*}.255" 9
    echo "已发送唤醒包到 $PCMAC"
    ;;
  stop)
    HOME=/data DROPBEAR_PASSWORD="$PC_PASS" ./dbclient -y -T \
      "$PC_USER@$PCIP" "shutdown /s /f /t 0"
    echo "已发送关机指令到 $PCIP"
    ;;
  *)
    echo "用法: pc.sh start|stop"
    exit 1
    ;;
esac
