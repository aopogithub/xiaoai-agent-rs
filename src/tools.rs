//! 工具定义与执行。exec 已实现；play_music / set_loop 待点歌模块接入。
use serde_json::{json, Value};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub static CONTINUE_LISTEN: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
pub const CMD_TIMEOUT: Duration = Duration::from_secs(30);
pub const CMD_OUTPUT_CAP: usize = 4000;

pub fn tool_defs() -> Value {
    let mut defs = json!([{
        "type": "function",
        "function": {
            "name": "exec",
            "description": "在音箱上执行 shell 命令，返回 stdout 和 stderr。",
            "parameters": {
                "type": "object",
                "properties": {"command": {"type": "string", "description": "要执行的 shell 命令"}},
                "required": ["command"]
            }
        }
    }, {
        "type": "function",
        "function": {
            "name": "play_music",
            "description": "点歌播放：先搜本地曲库，没有转发原厂音乐服务。",
            "parameters": {
                "type": "object",
                "properties": {"query": {"type": "string",
                    "description": "歌名、歌手或关键词；随机播放时填空字符串"}},
                "required": ["query"]
            }
        }
    }, {
        "type": "function",
        "function": {
            "name": "set_loop",
            "description": "开启或关闭单曲循环（当前这首歌播完自动重播）。",
            "parameters": {
                "type": "object",
                "properties": {"enabled": {"type": "boolean",
                    "description": "true 开启，false 关闭"}},
                "required": ["enabled"]
            }
        }
    }, {
        "type": "function",
        "function": {
            "name": "continue_listen",
            "description": "回复后继续听用户说话（免唤醒续听）。当你向用户提问、需要用户补充信息或确认时调用；不需要用户回应时不要调用。",
            "parameters": {"type": "object", "properties": {}}
        }
    }]);
    if let Some(a) = defs.as_array_mut() {
        a.extend(crate::plugins::tool_defs());
    }
    defs
}

pub fn run_tool(name: &str, args: &Value) -> String {
    match name {
        "exec" => run_exec(args["command"].as_str().unwrap_or("")),
        "play_music" => crate::music::play_music_defer(args["query"].as_str().unwrap_or(""), true),
        "set_loop" => { *crate::music::LOOP.lock().unwrap() =
            args["enabled"].as_bool().unwrap_or(false);
            if args["enabled"].as_bool().unwrap_or(false) {
                "已开启单曲循环。".to_string()
            } else { "已关闭单曲循环。".to_string() } }
        "continue_listen" => { *CONTINUE_LISTEN.lock().unwrap() = true; "已安排续听。".to_string() }
        _ => crate::plugins::run_tool(name, args)
            .unwrap_or_else(|| "[未知工具]".to_string()),
    }
}

pub fn run_exec(command: &str) -> String {
    eprintln!("exec: {command}");
    let mut child = match Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return format!("[命令启动失败: {e}]"),
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = String::new();
                if let Some(mut so) = child.stdout.take() {
                    let _ = so.read_to_string(&mut out);
                }
                if let Some(mut se) = child.stderr.take() {
                    let mut err = String::new();
                    let _ = se.read_to_string(&mut err);
                    out.push_str(&err);
                }
                if !status.success() {
                    out.push_str(&format!("\n[exit code {}]", status.code().unwrap_or(-1)));
                }
                let out = out.trim().to_string();
                let out: String = out.chars().take(CMD_OUTPUT_CAP).collect();
                return if out.is_empty() { "[无输出]".into() } else { out };
            }
            Ok(None) => {
                if start.elapsed() > CMD_TIMEOUT {
                    let _ = child.kill();
                    return format!("[命令超时 {} 秒被终止]", CMD_TIMEOUT.as_secs());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return format!("[命令执行失败: {e}]"),
        }
    }
}
