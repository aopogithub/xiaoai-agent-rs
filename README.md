# xiaoai-agent-rs

语音助手 Rust 版：单二进制直接跑在小爱音箱（OH2P）上。

架构：原厂唤醒/ASR -> LD_PRELOAD 钩子隔离原厂 TTS 并拦截小爱执行
-> 本程序请求 LLM -> 原厂 TTS 播报。
家电/闹钟/提醒走原厂执行+原厂播报。

## 控制台

![总览](docs/console-overview-v2.png)

![设置](docs/console-settings-v2.png)

## 安装

前置：音箱已刷 OH2P 补丁固件、SSH 已开。刷机步骤见 [open-xiaoai]([https://github.com/idootop/open-xiaoai/tree/main/packages/client-patch](https://github.com/idootop/open-xiaoai/blob/main/docs/flash.md))；现成的 OH2P 1.62.41 补丁固件（root-patched.squashfs 等）在本仓库 Release 的 oh2p-1.62.41-patched.tar.gz。

SSH 进音箱执行一条命令：

    curl -L https://gitee.com/fanao/xiaoai-agent-rs/releases/download/v0.1.0/install-speaker.sh | sh

装完打开 http://音箱IP:18802，默认密码 admin，登录后改密码并配置模型。
已有配置/记忆/历史不会被覆盖，重复执行即升级。

## 构建

aarch64-unknown-linux-musl 静态二进制：`sh build.sh`
（需 rustup target add aarch64-unknown-linux-musl，apt install gcc-aarch64-linux-gnu）

## 助手开关

控制台「设置」页有助手开关，默认开启。关闭后去掉钩子、不走 LLM，
恢复原厂小爱功能；重新开启即恢复助手。切换会重启原厂语音服务，约几秒。
