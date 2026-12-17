# xiaoai-agent-rs

小度语音助手 Rust 版：单二进制直接跑在小爱音箱（OH2P）上。

架构：原厂唤醒/ASR -> LD_PRELOAD 钩子截获识别文本并拦截小爱执行
-> 本程序请求 LLM -> 原厂 TTS 播报 / mediaplayer 点歌。
不再需要桥接器、client 和 Kali 主机。

构建：aarch64-unknown-linux-musl 静态二进制。
