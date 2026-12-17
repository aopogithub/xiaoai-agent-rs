# xiaoai-agent-rs

语音助手 Rust 版：单二进制直接跑在小爱音箱（OH2P）上。

架构：原厂唤醒/ASR -> LD_PRELOAD 钩子截获识别文本并拦截小爱执行
-> 本程序请求 LLM -> 原厂 TTS 播报 / mediaplayer 点歌。
不再需要桥接器、client 和 Kali 主机。

构建：aarch64-unknown-linux-musl 静态二进制。

## 部署

前置：音箱已刷 OH2P 补丁固件、SSH 已开；本机有 Rust 工具链
（rustup target add aarch64-unknown-linux-musl，apt install gcc-aarch64-linux-gnu sshpass）。

    SPEAKER_IP=192.168.1.x SSH_PASSWORD=xxx sh install.sh

脚本会：编译 -> 部署钩子到 /data/xiaoai-hook -> 部署 agent 到
/data/xiaoai-agent（已有配置/记忆/历史不覆盖）-> 写 /data/init.sh
开机自启 -> 重启原厂语音服务并启动 agent。
然后打开 http://音箱IP:18802 设置控制台密码、配置模型。

音箱端直接安装（预编译包在 Gitee Release，音箱直连 GitHub 不通）：

    curl -L https://gitee.com/fanao/xiaoai-agent-rs/releases/download/v0.1.0/install-speaker.sh | sh
