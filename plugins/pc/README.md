# 电脑开关机

喊「打开电脑」用 WOL 唤醒，喊「关闭电脑」SSH 到 Windows 执行关机。

配置：
- 电脑 IP、Windows 用户名、Windows 密码必填
- 电脑 MAC 可留空，电脑开机时自动从 ARP 获取；但 WOL 需要支持唤醒的那块网卡 MAC，建议手动填

依赖同目录 wol、dbclient。Windows 需开启 OpenSSH 服务端，网卡需开启网络唤醒。
