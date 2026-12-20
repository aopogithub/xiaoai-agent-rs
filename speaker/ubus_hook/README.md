# 原厂播放拦截钩子（xiaoai-agent-rs）

目标：在 `mico_aivs_lab` 进程内部观察原厂小爱发出的 ubus / shell 命令，
并按对话来源隔离原厂播放/TTS 命令，由 xiaoai-agent-rs 接管对话与播报。

当前行为：

- 所有调用照常记录到日志。
- 在 `aivs::Instruction::build` 入口按 `dialog_id` 隔离原厂 TTS 与 agent TTS：
  - 钩子从 `SpeechRecognizer.*` 指令记录用户对话的 `dialog_id`。
  - 对同一 `dialog_id` 下的 `SpeechSynthesizer.*` 指令（`Speak`、`SpeakStream`、
    `FinishSpeakStream` 等），若与 `/tmp/xiaodu_allow_dialog` 不匹配，则不调用真实
    `Instruction::build`，直接返回 0，让原厂指令在进入 `TTSHandle` 全局状态机前消失。
  - agent 的 `mibrain text_to_speech` 也会生成 `SpeechSynthesizer.Speak`，但它使用新的
    内部 `dialog_id`，没有对应的 `SpeechRecognizer` 指令；钩子据此放行，避免误伤
    agent TTS。
  - 原厂家电/闹钟/提醒对话的 `dialog_id` 与 `/tmp/xiaodu_allow_dialog` 精确一致时，
    `SpeechSynthesizer.*` 同样放行。
  - `XIAODU_UBUS_HOOK_OBSERVE=1` 时只记录不丢弃。
  - 这样在普通对话中，原厂不再碰 `TTSHandle` 的全局 `streaming_path_` / `streaming_fd_`
    状态，agent 独占该状态机，不再依赖时序等待。
- `mico_aivs_lab` 发往 `mediaplayer` 的 `player_play*` 调用
  （`player_play_url`、`player_play_music`、`player_play_operation`）
  按 ubus 参数里的 `dialog_id` 判断：
  - 属于 `SpeechRecognizer.*` 记录的用户对话且未命中 `/tmp/xiaodu_allow_dialog` 时，
    不执行真实 ubus 调用，直接返回成功，并在日志中记为 `suppress obj=...`。
  - 不在用户对话记录里的内部 `dialog_id`（包括 agent 重新发起的指令）放行，
    调用真实 `ubus_invoke_fd`，日志记为 `invoke obj=...`。
- `ubus_invoke_fd` 日志在 `method` 后、`msg` 前输出 `dialog=<id>` 和
  `reason=<user_dialog|internal|allow_dialog|missing_dialog|observe|other>`，
  避免长 `msg` 截断导致看不到关键判断依据。
- 每次经过 `ubus_invoke_fd` 的调用（无论放行还是丢弃）都会额外向
  `/tmp/hook_calls.log` 追加一行完整调用记录：
  `[<秒>.<微秒>] method=<方法名> args=<完整参数>`。
  参数使用 blobmsg 解码后完整输出，不截断；该日志只做记录，不影响现有
  放行/丢弃逻辑。
- 非观测模式下同时吞掉 `mico_aivs_lab` 对 `/tmp/tts/` 下流式 FIFO 的
  `write` / `fwrite`，作为原厂 `SpeakStream` 音频通道的兜底（日志记为
  `suppress write ...`）。
- 为避免误伤 xiaoai-agent-rs 的 TTS：钩子每次拦截 `/tmp/tts` 写入前读取
  `/tmp/xiaodu_agent_tts`，目标 fd 的真实路径与标记内容逐字节完全一致时放行；
  标记缺失、读取失败或内容不一致时，仅对不可 seek 的流式 FIFO 继续吞掉。
  不使用时间窗口。
- 补充：`mibrain text_to_speech` 带 `save=1`（agent TTS）时，`mico_aivs_lab`
  在调用返回前就同步写完 `/tmp/tts/` 下的普通文件，agent 拿到路径后再写标记
  已经晚于全部写入。因此普通文件写入直接放行；原厂 `SpeakStream` 的流式播报
  写的是 FIFO，未命中放行标记时照常吞掉。
- 家电/闹钟/提醒类指令放行：钩子每次 suppress 前读取
  `/tmp/xiaodu_allow_dialog`，对 `player_play*` 从 ubus 参数取 `dialog_id`，
  对 `/tmp/tts/tts_<dialog_id>_<ts>_<us>.mp3` 从路径取 `dialog_id`，与标记内容
  逐字节完全一致时放行；其余用户对话的 `player_play*` 照常吞掉，内部 dialog
  按上面的隔离规则放行。标记不删除，dialog_id 每次唯一，旧标记不会匹配新指令。
- 不拦截 `sendto` 控制帧，也不拦截 `mibrain` / `miio` / `alarm` 等业务调用。
- 钩子只对 `mico_aivs_lab` 生效，不影响 xiaoai-agent-rs 自己发起的
  `mibrain text_to_speech` / `mediaplayer` 调用。
- 说明：这里隔离的是云端对话 TTS（`SpeechSynthesizer.*`）。其它服务直接调用
  `mibrain text_to_speech` 仍会共用 `mico_aivs_lab` 的全局 `TTSHandle`；如果未来需要
  与 agent 播报真正并发，需要另做 TTS 状态实例隔离或绕开 mico TTS。

## 钩子范围

- `ubus_lookup_id`：记录对象名到 id 的映射
- `ubus_invoke_fd`：记录 `obj`、`method`、`timeout`、`fd` 和解码后的 blobmsg 参数
- `system` / `popen`：记录 shell 命令
- `sendto`：设置 `XIAODU_UBUS_HOOK_SENDTO=1` 时记录 fd、长度、目标地址和前 32 字节
- `write` / `fwrite`：设置 `XIAODU_UBUS_HOOK_IO=1` 时记录 fd、长度、路径和前 32 字节

观测开关：

- `XIAODU_UBUS_HOOK_OBSERVE=1`：只记录不拦截，并隐式打开 SENDTO / IO 日志
- `XIAODU_UBUS_HOOK_SENDTO=1`：记录 `sendto`
- `XIAODU_UBUS_HOOK_IO=1`：记录 `write` / `fwrite`

日志默认写到音箱的 `/tmp/xiaoai_ubus_hook.log`，可用 `XIAODU_UBUS_LOG` 覆盖。
钩子只在 `/proc/self/exe` 为 `mico_aivs_lab` 时生效，不会影响其子进程。

隔离日志示例：

```text
suppress instruction ns=SpeechSynthesizer name=Speak dialog=<用户 dialog_id>
allow instruction ns=SpeechSynthesizer name=Speak dialog=<内部 dialog_id> reason=internal
allow instruction ns=SpeechSynthesizer name=Speak dialog=<用户 dialog_id> reason=allow_dialog
```

## 流式播报观测结论（ROM 1.62.41）

- `mico_aivs_lab` 的 `sendto` 都是小控制帧（约 6～164 字节），目标是
  `/tmp/mibrain_service/usock/common.usock` 和 `/tmp/mipns/usock/speech.usock`，
  不携带音频数据；`mipns` 的 `speech.usock` 不是流式 TTS 音频通道。
- `Speak`（文件 TTS）和 `SpeakStream`（流式 TTS）最终都会调用
  `mediaplayer.player_play_url`，URL 指向
  `http://localhost:8888//tmp/tts/tts_<dialog>_<ts>.mp3`。
- 流式会话中 `mico_aivs_lab` 通过 `write` 持续写入 `/tmp/tts/` 下的 FIFO，
  `nano_httpd` 提供 HTTP，`mediaplayer` 拉流播放；普通 TTS 也写入同一目录。
- 因此正常模式同时拦截 `player_play*` 和 `/tmp/tts/` 写入；`sendto` 与云端家电
  执行链路保持放行。

## 构建

设备是 ARM32 hard-float + glibc 2.25。必须直接链接设备原机的
`libc.so.6` / `libdl.so.2`，不能链接 Kali 自带的 glibc 2.43，
否则会带出设备不支持的 `dlsym@GLIBC_2.34` 等符号。

```bash
DEVICE_LIBC_DIR=/tmp/armhf-device-sysroot-225/lib \
CC=/opt/armhf-toolchain-16/usr/bin/arm-linux-gnueabihf-gcc-16 \
bash speaker/ubus_hook/build.sh
```

预编译产物 `libxiaoai_ubus_hook.so` 已入仓（`speaker/ubus_hook/libxiaoai_ubus_hook.so`），
部署时复制到音箱 `/data/xiaoai-hook/libxiaoai_ubus_hook.so`。源码改动后需重新编译并更新该文件；
构建后检查符号版本：

```bash
readelf -V speaker/ubus_hook/libxiaoai_ubus_hook.so
```

## 音箱端启用

备份 `/etc/init.d/mico_aivs_lab`，只在 `start_service` 里加：

```sh
procd_set_param env \
    LD_PRELOAD=/data/xiaoai-hook/libxiaoai_ubus_hook.so \
    XIAODU_UBUS_HOOK_SENDTO=1
```

需要只观测不拦截时，临时加上 `XIAODU_UBUS_HOOK_OBSERVE=1`，观察完成后移除并重启
`mico_aivs_lab`。

然后重启 `mico_aivs_lab`。实验结束后移除该环境变量并重启，恢复原厂启动方式。
不要使用 `killall` 直接杀原厂进程。
