#!/bin/sh
# 交叉编译 aarch64 musl 静态二进制（音箱 OH2P）
# 前置：rustup target add aarch64-unknown-linux-musl；apt install gcc-aarch64-linux-gnu
set -e
export PATH="$HOME/.cargo/bin:$PATH"
export CC_aarch64_unknown_linux_musl=aarch64-linux-gnu-gcc
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=aarch64-linux-gnu-gcc
cargo build --release --target aarch64-unknown-linux-musl
ls -la target/aarch64-unknown-linux-musl/release/xiaoai-agent
