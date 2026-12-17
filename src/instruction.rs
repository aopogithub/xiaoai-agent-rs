//! 读原厂 instruction.log 截获识别文本（open-xiaoai 同款做法）：
//! /tmp/mico_aivs_lab/instruction.log 每行一条 JSON 指令，
//! RecognizeResult 的 payload.results[].text 即识别文本。
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::process::Command;
use std::time::Duration;

pub const INSTRUCTION_LOG: &str = "/tmp/mico_aivs_lab/instruction.log";

pub struct Heard {
    pub text: String,
    /// 原厂已执行的家电/场景结果（Toast 带 disclaimer 时），如「小事儿」
    pub native_done: Option<String>,
}

/// 轮询监听，识别到最终文本时回调。启动时从文件末尾开始，
/// 文件变小（原厂清空/重建）则回到开头。
/// 识别后等 1.5 秒收集同 dialog 的 Toast，判断原厂是否已执行家电控制。
pub fn monitor<F: FnMut(&Heard)>(mut on_text: F) {
    let mut offset: u64 = std::fs::metadata(INSTRUCTION_LOG)
        .map(|m| m.len())
        .unwrap_or(0);
    let mut partial = String::new();
    let mut last_dialog = String::new();
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let Ok(mut f) = std::fs::File::open(INSTRUCTION_LOG) else {
            continue;
        };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < offset {
            offset = 0;
            partial.clear();
        }
        if len == offset {
            continue;
        }
        if f.seek(SeekFrom::Start(offset)).is_err() {
            continue;
        }
        let mut buf = String::new();
        if f.read_to_string(&mut buf).is_err() {
            continue;
        }
        offset = len;
        partial.push_str(&buf);
        while let Some(pos) = partial.find('\n') {
            let line: String = partial.drain(..=pos).collect();
            if let Some((dialog, text)) = parse_recognize(line.trim()) {
                if dialog != last_dialog && !text.is_empty() {
                    last_dialog = dialog.clone();
                    // 只有疑似家电指令才等 Toast，普通对话零延迟
                    let native_done = if looks_like_home(&text) {
                        // 家电/闹钟/提醒：原厂执行+原厂播报，agent 闭嘴。
                        // 写放行标记，钩子按 dialog_id 放行原厂 player_play*；
                        // 流式播报 agent 不 stop 即可。空串=不播报。
                        let _ = std::fs::write("/tmp/xiaodu_allow_dialog", &dialog);
                        Some(String::new())
                    } else {
                        None
                    };
                    on_text(&Heard { text, native_done });
                }
            }
        }
    }
}

fn parse_recognize(line: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v["header"]["name"].as_str()? != "RecognizeResult" {
        return None;
    }
    if v["payload"]["is_final"].as_bool() != Some(true) {
        return None;
    }
    let dialog = v["header"]["dialog_id"].as_str().unwrap_or("").to_string();
    let text = v["payload"]["results"][0]["text"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    Some((dialog, text))
}

/// 原厂 TTS 播报：先合成存文件，再由 agent 自己调 mediaplayer 播放。
/// 不能用 play=1：播报走 mico_aivs_lab 进程的 player_play_url，
/// 会被钩子 suppress 误伤；agent 进程不在钩子范围内。
pub fn speak(text: &str) {
    let payload = serde_json::json!({"text": text, "save": 1}).to_string();
    let mut out = String::new();
    for attempt in 0..3 {
        match Command::new("ubus")
            .args(["call", "mibrain", "text_to_speech", &payload])
            .output()
        {
            Ok(o) => {
                out = String::from_utf8_lossy(&o.stdout).to_string();
                if out.contains(\"path\") { break; }
                eprintln!("tts attempt {attempt}: {out}");
            }
            Err(e) => eprintln!("tts failed: {e}"),
        }
        std::thread::sleep(Duration::from_millis(600));
    }
    let v: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
    let info: Value = v["info"].as_str()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    let Some(path) = info["path"].as_str() else {
        eprintln!("tts no path: {out}");
        return;
    };
    // 标记 agent 的 TTS FIFO 路径，钩子只放行写这个文件的 write
    let _ = std::fs::write("/tmp/xiaodu_agent_tts", path);
    let url = format!("http://localhost:8888/{path}");
    let payload = serde_json::json!({
        "url": url, "type": 1, "media": "mibrain",
    }).to_string();
    match Command::new("ubus")
        .args(["call", "mediaplayer", "player_play_url", &payload])
        .output()
    {
        Ok(o) => eprintln!("play: {}", String::from_utf8_lossy(&o.stdout).trim()),
        Err(e) => eprintln!("play failed: {e}"),
    }
    // 轮询播放状态，确定停止后删标记（status: 1=播放中 3=停止）
    std::thread::spawn(move || {
        let mut seen_playing = false;
        for _ in 0..240 {
            std::thread::sleep(Duration::from_millis(500));
            let out = Command::new("ubus")
                .args(["call", "mediaplayer", "player_get_play_status"])
                .output();
            let Ok(out) = out else { continue };
            let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
            let info: Value = v["info"].as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            match info["status"].as_i64() {
                Some(1) => seen_playing = true,
                Some(0) | Some(3) if seen_playing => break,
                _ => {}
            }
        }
        let _ = std::fs::remove_file("/tmp/xiaodu_agent_tts");
    });
}

/// 识别后短暂收集同 dialog 的 Toast：带 disclaimer 说明是米家
/// 手动控制/场景，原厂云端已执行，agent 只需确认。
fn collect_native_done(dialog: &str, offset: &mut u64, partial: &mut String) -> Option<String> {
    let deadline = std::time::Instant::now() + Duration::from_millis(2500);
    let mut alert_seen = false;
    loop {
        while let Some(pos) = partial.find('\n') {
            let line: String = partial.drain(..=pos).collect();
            let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
            if v["header"]["dialog_id"].as_str() != Some(dialog) {
                continue;
            }
            let name = v["header"]["name"].as_str().unwrap_or("");
            if name == "Toast" && v["payload"]["disclaimer"].is_string() {
                return Some(v["payload"]["text"].as_str().unwrap_or("好了").to_string());
            }
            // 闹钟/提醒：原厂 SetAlert 已执行，Speak 是确认语
            if name == "SetAlert" || name == "DeleteAlert" {
                alert_seen = true;
            }
            if name == "Speak" {
                if let Some(t) = v["payload"]["text"].as_str() {
                    if !t.is_empty() {
                        return Some(t.to_string());
                    }
                }
            }
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        let Ok(mut f) = std::fs::File::open(INSTRUCTION_LOG) else { continue };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len <= *offset {
            continue;
        }
        if f.seek(SeekFrom::Start(*offset)).is_err() {
            continue;
        }
        let mut buf = String::new();
        if f.read_to_string(&mut buf).is_err() {
            continue;
        }
        *offset = len;
        partial.push_str(&buf);
    }
    None
}

/// 停掉原厂流式 TTS（SpeakStream 不走 player_play_url，钩子吞不住）。
/// 桥接器验证过的方法：mediaplayer stop media=mibrain。
pub fn stop_native_tts() {
    // 无 media 的 stop 立即静音流式 TTS；pnshelper event 6 结束原厂会话
    let _ = Command::new("ubus")
        .args(["-t", "1", "call", "mediaplayer", "player_play_operation",
               "{\"action\":\"stop\"}"])
        .output();
    let _ = Command::new("ubus")
        .args(["-t", "1", "call", "pnshelper", "event_notify",
               "{\"src\":3,\"event\":6}"])
        .output();
}

fn looks_like_home(text: &str) -> bool {
    // 米家控制例外（控制台可配）：命中则拦截原厂、交给 LLM。
    // 未配置时默认电脑/计算机（助手的活）。
    let cfg = crate::config::Config::load(
        &std::env::var("XIAODU_CONFIG").unwrap_or_else(|_| "config.json".into()),
    );
    let exceptions = cfg.native_exceptions
        .unwrap_or_else(|| vec!["电脑".into(), "计算机".into()]);
    if exceptions.iter().any(|e| !e.is_empty() && text.contains(e.as_str())) {
        return false;
    }
    const KEYS: &[&str] = &[
        "灯", "空调", "窗帘", "电视", "风扇", "插座", "开关", "扫地",
        "热水器", "加湿器", "净化器", "门锁", "摄像头", "温度", "亮度",
        "打开", "关闭", "关掉", "开启", "调到", "调高", "调低",
        "闹钟", "提醒", "叫醒", "叫我", "定时",
    ];
    KEYS.iter().any(|k| text.contains(k))
}
