# DDNS 插件（ddns-go）构建说明

上游：jeessy2/ddns-go v6.18.2（MIT），Kali 源码在 /root/ddns-go-src。
本仓库只存改过的文件，完整上游源码不入仓。

## 改动文件
- `console.css`：控制台风格覆盖，追加到上游 `static/common.css` 末尾
  （全宽、隐藏自带页眉、深浅色跟随控制台）。
- `src/writing.html`：覆盖上游 `web/writing.html`。
- `src/i18n.js`：覆盖上游 `static/i18n.js`（默认中文）。

## 重编译（Kali 上）
1. 按上面对应关系把三个文件放进上游源码树。
2. 交叉编译：
   ```
   GOOS=linux GOARCH=arm64 CGO_ENABLED=0 GOPROXY=https://goproxy.cn,direct \
     go build -trimpath -ldflags "-s -w" -o /tmp/ddns-go .
   upx --best /tmp/ddns-go
   ```
3. 产物约 4MB，替换本目录 `ddns-go` 二进制后提交；
   音箱端更新同 dufs：停服务、覆盖插件目录、重启 agent。

## 运行
服务插件，监听 127.0.0.1:9876，配置 `ddns_config.yaml` 在插件目录，
经控制台 /plugin-page/ddns/ 代理，复用控制台登录自动登入。
安装插件时 src/ 源码目录不会下到音箱。
