//! 读原厂 instruction.log 截获识别文本（open-xiaoai 同款做法）：
//! /tmp/mico_aivs_lab/instruction.log 每行一条 JSON 指令，
//! RecognizeResult 的 payload.results[].text 即识别文本。
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::process::Command;
use std::time::Duration;


pub const INSTRUCTION_LOG: &str = "/tmp/mico_aivs_lab/instruction.log";

pub struct Heard {
    pub dialog: String,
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
                    let local_ctrl = crate::music::local_active()
                        && ["暂停", "继续播放", "停止播放", "停了吧", "继续放"].iter().any(|w| text.contains(w));
                    // 本地播放接管：暂停/继续不放行原厂，防原厂队列恢复
                    let native_done = if looks_like_home(&text) && !local_ctrl && !crate::plugins::session_active() {
                        // 家电/闹钟/提醒：原厂执行+原厂播报，agent 闭嘴。
                        // 写放行标记，钩子按 dialog_id 放行原厂 player_play*；
                        // 流式播报 agent 不 stop 即可。空串=不播报。
                        let _ = std::fs::write("/tmp/xiaodu_allow_dialog", &dialog);
                        Some(String::new())
                    } else {
                        None
                    };
                    on_text(&Heard { dialog: dialog.clone(), text, native_done });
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
                if out.contains("path") { break; }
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

/// 放行词表：native.json 实时加载（与 config.json 同目录），
/// 字段 exceptions/fast/devices/actions/keywords，缺省用内置表。
fn native_lists() -> serde_json::Value {
    let cfg_path = std::env::var("XIAODU_CONFIG").unwrap_or_else(|_| "config.json".into());
    let dir = std::path::Path::new(&cfg_path).parent()
        .map(|p| p.to_path_buf()).unwrap_or_default();
    std::fs::read_to_string(dir.join("native.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(serde_json::Value::Null)
}

fn list_of(v: &serde_json::Value, key: &str, def: &[&str]) -> Vec<String> {
    v[key].as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_else(|| def.iter().map(|s| s.to_string()).collect())
}

fn looks_like_home(text: &str) -> bool {
    // 米家控制例外（控制台可配）：命中则拦截原厂、交给 LLM。
    // 未配置时默认电脑/计算机（助手的活）。
    let lists = native_lists();
    let exceptions = list_of(&lists, "exceptions", &["电脑", "计算机"]);
    if exceptions.iter().any(|e| !e.is_empty() && text.contains(e.as_str())) {
        return false;
    }
    // 精确模式快通道：动词+设备 / 设备+动作，命中直接放行
    let devices = list_of(&lists, "devices", &[
        "灯", "空调", "电视", "风扇", "窗帘", "热水器", "加湿器",
        "净化器", "插座", "扫地机器人", "扫地机", "门锁", "摄像头",
        "投影仪", "音箱", "冰箱", "洗衣机", "电饭煲", "微波炉"]);
    const VERBS: &[&str] = &["打开", "开启", "关掉", "关闭", "开", "关"];
    let actions = list_of(&lists, "actions", &[
        "制冷", "制热", "除湿", "送风", "风速调高", "风速调低",
        "风速大一点", "风速小一点", "温度调高", "温度调低",
        "亮一点", "暗一点", "调亮", "调暗", "拉上", "拉开",
        "音量调高", "音量调低", "声音大一点", "声音小一点"]);
    let exact = devices.iter().any(|d| {
        text.contains(d) && (VERBS.iter().any(|v| {
            text.contains(&format!("{v}{d}")) || text.contains(&format!("把{d}"))
        }) || actions.iter().any(|a| text.contains(a.as_str())))
    }) || (text.contains("空调") && text.contains("度"));
    // 天气/温度/闹钟提醒类同样快通道：分类延迟会让放行标记赶不上原厂播报
    let custom = list_of(&lists, "custom", &[]);
    if custom.iter().any(|k| !k.is_empty() && text.contains(k.as_str())) {
        return true;
    }
    let fast = list_of(&lists, "fast", &[
        "天气", "气温", "温度", "下雨", "下雪", "空气质量", "湿度",
        "闹钟", "提醒我", "叫醒", "叫我起床",
        "停止", "暂停", "继续播放", "下一首", "上一首", "切歌",
        "音量", "声音大", "声音小", "大声点", "小声点", "大点声", "小点声"]);
    if exact || fast.iter().any(|k| !k.is_empty() && text.contains(k.as_str())) {
        return true;
    }
    let keys = list_of(&lists, "keywords", &[
        "灯", "空调", "窗帘", "电视", "风扇", "插座", "开关", "扫地",
        "热水器", "加湿器", "净化器", "门锁", "摄像头", "温度", "亮度",
        "打开", "关闭", "关掉", "开启", "调到", "调高", "调低",
        "闹钟", "提醒", "叫醒", "叫我", "定时",
        "天气", "气温", "下雨", "下雪", "空气质量"]);
    keys.iter().any(|k| !k.is_empty() && text.contains(k.as_str()))
}




/// 开/关钩子：关=卸载 bind mount 并重启原厂语音服务（无 LD_PRELOAD），
/// 恢复原厂小爱；开=重新挂载钩子启动脚本并重启。
pub fn set_hook_enabled(enabled: bool) {
    let script = if enabled {
        "mount --bind /data/xiaoai-hook/mico_aivs_lab.hook /etc/init.d/mico_aivs_lab; /etc/init.d/mico_aivs_lab restart"
    } else {
        "umount /etc/init.d/mico_aivs_lab 2>/dev/null; /etc/init.d/mico_aivs_lab restart"
    };
    eprintln!("set_hook_enabled {enabled}");
    let _ = Command::new("sh").args(["-c", script]).output();
}
