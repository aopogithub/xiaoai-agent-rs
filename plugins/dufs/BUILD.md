# 文件管理器插件（dufs）构建说明

上游：JunWan666/dufs（中文增强版），Kali 源码在 /root/dufs-src。
本仓库只存改过的文件，完整上游源码不入仓。

## 改动文件
- `assets/index.html` / `assets/index.js` / `assets/index.css`：
  覆盖上游同名 assets。改动包括：编辑/移动/重命名弹窗、
  弹窗按父窗口可视区定位限高、暗色主题自带变量、
  头部宽度与文件列表对齐、主题经 cookie 跟随控制台。

## 重编译（Kali 上）
1. 把本目录 `assets/` 三件套拷进上游源码 `assets/` 覆盖。
2. 交叉编译（构建号每次递增，用于破浏览器 JS/CSS 缓存）：
   ```
   export PATH="$HOME/.cargo/bin:$PATH"
   export CC_aarch64_unknown_linux_musl=aarch64-linux-gnu-gcc
   export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=aarch64-linux-gnu-gcc
   export DUFS_BUILD_ID=1.1.x-$(date +%H%M)
   cargo build --release --no-default-features --target aarch64-unknown-linux-musl
   cp target/aarch64-unknown-linux-musl/release/dufs /tmp/dufs
   upx -9 /tmp/dufs
   ```
3. 产物约 1.5MB，替换本目录 `dufs` 二进制后提交；
   音箱端更新：killall dufs 后覆盖
   `/data/xiaoai-agent/plugins/dufs/dufs` 再重启 agent。

## 运行
服务插件，监听 127.0.0.1:9877，根目录默认 /data，
经控制台 /plugin-page/dufs/ 代理（框架 path_prefix 保留前缀），
复用控制台登录。安装插件时 assets/ 源码目录不会下到音箱。
