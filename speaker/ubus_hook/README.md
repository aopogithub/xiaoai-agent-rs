# 原厂播放拦截钩子（xiaoai-agent-rs）

目标：在 `mico_aivs_lab` 进程内部观察原厂小爱发出的 ubus / shell 命令，
并无条件吞掉原厂播放/TTS 命令，由 xiaoai-agent-rs 接管对话与播报。

当前行为：

- 所有调用照常记录到日志。
- `mico_aivs_lab` 发往 `mediaplayer` 的 `player_play*` 调用
  （`player_play_url`、`player_play_music`、`player_play_operation`）
  一律会被吞掉：不执行真实 ubus 调用，直接返回成功，并在日志中记为
  `suppress obj=...`，不再检查 `/tmp` 下的 flag。
- 钩子只对 `mico_aivs_lab` 生效，不影响 xiaoai-agent-rs 自己发起的
  `mibrain text_to_speech` / `mediaplayer` 调用。

## 钩子范围

- `ubus_lookup_id`：记录对象名到 id 的映射
- `ubus_invoke_fd`：记录 `obj`、`method`、`timeout`、`fd` 和解码后的 blobmsg 参数
- `system` / `popen`：记录 shell 命令
- `sendto`：设置 `XIAODU_UBUS_HOOK_SENDTO=1` 时记录前 300 条摘要

日志默认写到音箱的 `/tmp/xiaodu_ubus_hook.log`，可用 `XIAODU_UBUS_LOG` 覆盖。
钩子只在 `/proc/self/exe` 为 `mico_aivs_lab` 时生效，不会影响其子进程。

## 构建

设备是 ARM32 hard-float + glibc 2.25。必须直接链接设备原机的
`libc.so.6` / `libdl.so.2`，不能链接 Kali 自带的 glibc 2.43，
否则会带出设备不支持的 `dlsym@GLIBC_2.34` 等符号。

```bash
DEVICE_LIBC_DIR=/tmp/armhf-device-sysroot-225/lib \
CC=/opt/armhf-toolchain-16/usr/bin/arm-linux-gnueabihf-gcc-16 \
bash speaker/ubus_hook/build.sh
```

预编译产物 `libxiaodu_ubus_hook.so` 已入仓（`speaker/ubus_hook/libxiaodu_ubus_hook.so`），
部署时复制到音箱 `/data/xiaoai-hook/libxiaodu_ubus_hook.so`。源码改动后需重新编译并更新该文件；
构建后检查符号版本：

```bash
readelf -V speaker/ubus_hook/libxiaodu_ubus_hook.so
```

## 音箱端启用

备份 `/etc/init.d/mico_aivs_lab`，只在 `start_service` 里加：

```sh
procd_set_param env \
    LD_PRELOAD=/data/xiaoai-hook/libxiaodu_ubus_hook.so \
    XIAODU_UBUS_HOOK_SENDTO=1
```

然后重启 `mico_aivs_lab`。实验结束后移除该环境变量并重启，恢复原厂启动方式。
不要使用 `killall` 直接杀原厂进程。
