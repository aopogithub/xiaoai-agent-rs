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

## 服务型插件（常驻进程 + 控制台页面）

manifest 加 `service` 字段：

```json
"service": {
  "command": "./myservice -l 127.0.0.1:9876",
  "port": 9876,
  "page_title": "我的服务"
}
```

- 插件启用时 agent 拉起进程，禁用/删除时杀掉，agent 启动自动拉起已启用的
- 服务只绑 127.0.0.1，控制台侧边栏出现 page_title 菜单，页面经控制台
  同端口 `/plugin-page/<目录>/` 反向代理访问，并注入控制台深色主题
- 示例见 `plugins/ddns`（ddns-go）

-  须为单条前台命令（如 ），不要写脚本再拉子进程、管道或自守护 fork；框架以独立进程组启动，禁用/删除时整组 kill。

## 会话型插件（session）

轮次型交互（游戏、问答）用会话扩展点：plugin.json 里声明 `session` 对象即为会话型插件。

```json
{
  "name": "成语接龙",
  "description": "说成语接龙开始游戏",
  "enabled": false,
  "session": {
    "trigger": "成语接龙",
    "timeout_secs": 10,
    "exit_words": ["退出", "不玩了"],
    "exit_reply": "好的，游戏结束。",
    "prompt": "玩成语接龙。上一句是「{last}」，用户说「{text}」。接一个成语，只回复成语加简短邀接话。"
  }
}
```

- `trigger`：触发词，命中进入会话；之后每句都路由给插件，不走原厂放行和主 LLM。
- `prompt`：精简提示词模板，`{text}` 是用户这句，`{last}` 是插件上一句回复。框架直调模型，不带工具、聊天记录和长期记忆。
- `command`：可选，代替 prompt。命令在插件目录执行，`PLUGIN_TEXT` 是用户这句，`PLUGIN_ARGS` 是 `{"last": "上一句回复"}`，stdout 即回复。
- ：可选，开场语，拼在第一句回复前面。
- `start_reply`：可选，开场语，拼在第一句回复前面。
- `polish`：可选，`{result}` 是 command 输出，LLM 只润色说法，失败播原句。
- 回复后自动静默唤醒续听；`timeout_secs` 秒没作答自动结束并播 `exit_reply`；命中 `exit_words` 立即结束播 `exit_reply`。
- 超时可在插件配置里声明 `timeout_secs` 字段覆盖 manifest 值。
