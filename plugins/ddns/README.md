# DDNS 插件

基于开源项目 [ddns-go](https://github.com/jeessy2/ddns-go)（MIT 协议），
自动检测公网 IP 变化并更新域名解析。

## 使用

1. 在插件页启用本插件
2. 控制台侧边栏出现「DDNS」页面，打开后按 ddns-go 界面配置
   DNS 服务商、密钥和域名
3. 配置保存在插件目录 `ddns_config.yaml`，禁用/删除插件前请备份

ddns-go 只监听本机 127.0.0.1:9876，页面经控制台同端口代理访问，
外部无法直连。
