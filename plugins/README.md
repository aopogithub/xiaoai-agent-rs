# 插件开发说明

插件放在音箱 `/data/xiaoai-agent/plugins/<名字>/`，改完下一句生效，不用重启。控制台插件页可启停、配置、删除、查看说明。

## 目录结构

```
plugins/
  pc/                 # 示例：电脑开关机
    plugin.json       # 插件声明（必需）
    config.json       # 用户配置（控制台写入，勿提交真实值）
    README.md         # 使用说明（控制台「说明」弹窗显示）
    pc.sh wol dbclient  # 插件自己的脚本与依赖，放同目录
```

## plugin.json

```json
{
  "name": "电脑开关机",
  "description": "喊打开电脑用 WOL 唤醒，关闭电脑 SSH 关机",
  "enabled": true,
  "triggers": [
    {"match": "打开电脑", "command": "./pc.sh start", "reply": "好的，正在打开电脑"}
  ],
  "tools": [
    {"name": "weather_now", "description": "查询当前天气", "command": "./weather.sh",
     "parameters": {"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]}}
  ],
  "schedules": [
    {"time": "08:00", "command": "./briefing.sh", "speak": true}
  ],
  "config": [
    {"key": "pc_ip", "label": "电脑 IP", "required": true},
    {"key": "pc_pass", "label": "Windows 密码", "type": "password", "required": true}
  ]
}
```

## 三种扩展点

- **triggers 触发词**：识别文本包含 `match` 时直接执行 `command`，不过 LLM、不走原厂。`reply` 为固定回复，缺省用命令 stdout，stdout 为空则不说话。
- **tools LLM 工具**：注入 LLM 工具列表，名字自动加 `plugin_` 前缀。`parameters` 为 JSON Schema，缺省无参数。工具返回值即命令 stdout。
- **schedules 定时任务**：每天 `time`（HH:MM）执行，`speak: true` 时播报 stdout。

## 配置

`config` 声明字段后，控制台卡片出现「配置」按钮，弹窗填写保存到插件目录 `config.json`。`required: true` 的字段未填时插件不允许开启。`type: "password"` 密码框显示。

## 命令执行环境

- 在插件目录下 `sh -c` 执行，相对路径可用（`./pc.sh`）
- 环境变量：`PLUGIN_TEXT` 原话、`PLUGIN_ARGS` 工具参数 JSON、`PLUGIN_<KEY>` 配置值（key 大写，如 `PLUGIN_PC_IP`）
- stdout 即回复/工具结果，stderr 只在失败时拼进回复
- 插件自己的脚本、二进制依赖都放插件目录，自包含
