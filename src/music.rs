//! 点歌：先查本地 Navidrome，精确匹配自己放；
//! 本地没有就 ai_service 转发原厂音乐服务自己找。
use serde_json::{json, Value};
use std::process::Command;
use std::time::Duration;

use std::sync::Mutex;
/// 当前播放（本地曲库）：(歌名, 歌手, 时长秒, 开始时间戳)
pub static CURRENT: Mutex<Option<(String, String, u64, u64, String)>> = Mutex::new(None);
pub static LOOP: Mutex<bool> = Mutex::new(false);
/// 待播放 URL：回复 TTS 念完后再放，避免被 TTS 顶掉
pub static PENDING: Mutex<Option<String>> = Mutex::new(None);
/// 暂停时冻结的进度（秒）
pub static FROZEN: Mutex<Option<u64>> = Mutex::new(None);
pub static USER_PAUSED: Mutex<bool> = Mutex::new(false);

/// 点播前先停原厂播放，TTS 才不会和原厂内容叠着、标记也能正常删
pub fn stop_native_if_pending() {
    if PENDING.lock().unwrap().is_some() {
        let _ = Command::new("ubus").args(["call", "mediaplayer",
            "player_play_operation", "{\"action\":\"stop\"}"]).output();
    }
}

pub fn flush_pending() {
    if let Some(url) = PENDING.lock().unwrap().take() {
        std::thread::spawn(move || {
            // 只等回复 TTS 念完（标记文件消失），不等原厂播放结束；
            // 原厂正在放有声/音乐时也要打断切到点播
            for _ in 0..40 {
                if !std::path::Path::new("/tmp/xiaodu_agent_tts").exists() { break; }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            let _ = Command::new("ubus").args(["call", "mediaplayer",
                "player_play_operation", "{\"action\":\"stop\"}"]).output();
            std::thread::sleep(std::time::Duration::from_millis(100));
            eprintln!("flush_pending: play {}", play_url(&url));
            std::thread::sleep(std::time::Duration::from_millis(1500));
            if !status()["playing"].as_bool().unwrap_or(false) {
                eprintln!("flush_pending: retry {}", play_url(&url));
            }
        });
    }
}

fn now_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs()).unwrap_or(0)
}

const COVER_MARKERS: &[&str] = &[
    "live", "翻唱", "cover", "remix", "伴奏", "dj版", "钢琴版", "吉他版",
    "纯音乐", "instrumental", "karaoke", "卡拉ok", "sped up", "slowed",
    "抖音版", "原唱：", "原唱:",
];

fn nav_cfg() -> Option<(String, String, String)> {
    let path = std::env::var("XIAODU_CONFIG").unwrap_or_else(|_| "config.json".into());
    let cfg: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let n = &cfg["navidrome"];
    Some((
        n["base"].as_str()?.trim_end_matches('/').to_string(),
        n["user"].as_str()?.to_string(),
        n["password"].as_str()?.to_string(),
    ))
}

fn urlenc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn search(query: &str) -> Vec<Value> {
    let Some((base, user, pass)) = nav_cfg() else { return vec![] };
    let mut songs = vec![];
    let mut queries = vec![query.to_string()];
    if let Some((_, title)) = query.rsplit_once('的') {
        if !title.trim().is_empty() { queries.push(title.trim().to_string()); }
    }
    for q in queries {
        let url = format!(
            "{base}/rest/search3?u={}&p={}&v=1.16.1&c=xiaoai-agent&f=json&query={}&songCount=20&albumCount=0&artistCount=0",
            urlenc(&user), urlenc(&pass), urlenc(&q)
        );
        if let Ok(resp) = ureq::get(&url).timeout(Duration::from_secs(8)).call() {
            if let Ok(data) = resp.into_json::<Value>() {
                if let Some(arr) = data["subsonic-response"]["searchResult3"]["song"].as_array() {
                    songs.extend(arr.iter().cloned());
                }
            }
        }
    }
    songs
}

fn stream_url(id: &str) -> Option<String> {
    let (base, user, pass) = nav_cfg()?;
    Some(format!(
        "{base}/rest/stream?id={}&u={}&p={}&v=1.16.1&c=xiaoai-agent&format=mp3&maxBitRate=320",
        urlenc(id), urlenc(&user), urlenc(&pass)
    ))
}

fn play_url(url: &str) -> bool {
    let payload = json!({"url": url, "type": 1, "media": "music"}).to_string();
    Command::new("ubus")
        .args(["call", "mediaplayer", "player_play_url", &payload])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("\"code\": 0")
            || String::from_utf8_lossy(&o.stdout).contains("\"code\":0"))
        .unwrap_or(false)
}

/// 转发原厂音乐服务：ai_service 喂文本，原厂自己搜歌播放（无确认语）
fn forward_native(text: &str) {
    let payload = json!({"nlp": 1, "nlp_text": text, "nlp_execute": 1}).to_string();
    let _ = Command::new("ubus")
        .args(["call", "mibrain", "ai_service", &payload])
        .output();
}

pub fn play_music(query: &str) -> String { play_music_defer(query, false) }

pub fn play_music_defer(query: &str, defer: bool) -> String {
    let query = query.trim().trim_matches(|c| c == '《' || c == '》');
    if query.is_empty() {
        forward_native("随机播放音乐");
        return "好的，随机放点音乐。".into();
    }
    let q = query.to_lowercase();
    let title_part = query.rsplit('的').next().unwrap_or(query).trim().to_lowercase();
    let mut cands: Vec<(i32, Value)> = search(query)
        .into_iter()
        .filter_map(|s| {
            let title = s["title"].as_str().unwrap_or("").to_lowercase();
            let artist = s["artist"].as_str().unwrap_or("").to_lowercase();
            let album = s["album"].as_str().unwrap_or("").to_lowercase();
            let text = format!("{title} {album}");
            if COVER_MARKERS.iter().any(|m| text.contains(m) && !q.contains(m)) {
                return None;
            }
            let mut score = 0;
            if title == title_part { score += 20; }
            else if title.contains(&title_part) || q.contains(&title) { score += 10; }
            if !artist.is_empty() && q.contains(&artist) && artist != title { score += 10; }
            if score >= 20 { Some((score, s)) } else { None }
        })
        .collect();
    cands.sort_by_key(|(sc, _)| -*sc);
    if let Some((_, song)) = cands.first() {
        let title = song["title"].as_str().unwrap_or("");
        let artist = song["artist"].as_str().unwrap_or("");
        if let Some(url) = song["id"].as_str().and_then(stream_url) {
            let ok = if defer {
                *PENDING.lock().unwrap() = Some(url.clone());
                true
            } else {
                play_url(&url)
            };
            if ok {
                let dur = song["duration"].as_u64().unwrap_or(0);
                *CURRENT.lock().unwrap() =
                    Some((title.to_string(), artist.to_string(), dur, now_s(),
                      song["id"].as_str().unwrap_or("").to_string()));
                return format!("正在播放{artist}的《{title}》。");
            }
        }
        return "播放失败。".into();
    }
    // 本地没有：转发原厂自己找
    forward_native(&format!("播放{query}"));
    format!("本地曲库没有《{title_part}》，让小爱找一下。")
}

/// 音乐状态：本地播放信息 + mediaplayer 实际状态
fn elapsed_of(pos: Option<u64>, started: u64, dur: u64, playing: bool) -> u64 {
    let live = pos.unwrap_or_else(|| now_s().saturating_sub(started)).min(dur);
    let mut f = FROZEN.lock().unwrap();
    if playing {
        *f = None;
        live
    } else {
        // 暂停/停止：首次观察到的进度冻结住，不再走
        *f.get_or_insert(live)
    }
}

pub fn status() -> Value {
    let out = Command::new("ubus")
        .args(["call", "mediaplayer", "player_get_play_status"])
        .output();
    let mut playing = false;
    let mut pos: Option<u64> = None;
    if let Ok(o) = out {
        let v: Value = serde_json::from_str(&String::from_utf8_lossy(&o.stdout))
            .unwrap_or(Value::Null);
        let info: Value = v["info"].as_str()
            .and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
        playing = info["status"].as_i64() == Some(1);
        pos = info["play_song_detail"]["position"].as_u64().map(|ms| ms / 1000);
    }
    let cur = CURRENT.lock().unwrap().clone();
    match cur {
        Some((title, artist, dur, started, _)) => json!({
            "playing": playing, "title": title, "artist": artist,
            "duration": dur, "elapsed": elapsed_of(pos, started, dur, playing),
            "source": "本地曲库", "loop": *LOOP.lock().unwrap(),
        }),
        None => json!({"playing": playing, "title": "", "artist": "",
                       "duration": 0, "elapsed": 0, "source": ""}),
    }
}

pub fn local_active() -> bool { CURRENT.lock().unwrap().is_some() }

/// 唤醒会停掉本地播放；对话结束且用户没主动暂停时，从冻结进度恢复
pub fn resume_after_wake() {
    if !local_active() || *USER_PAUSED.lock().unwrap() { return; }
    if status()["playing"].as_bool().unwrap_or(false) { return; }
    let elapsed = status()["elapsed"].as_u64().unwrap_or(0);
    std::thread::spawn(move || {
        for _ in 0..60 {
            if !std::path::Path::new("/tmp/xiaodu_agent_tts").exists() { break; }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        if *USER_PAUSED.lock().unwrap() { return; }
        eprintln!("resume_after_wake at {elapsed}");
        seek(elapsed);
    });
}

pub fn control(action: &str) {
    match action {
        "pause" => { *USER_PAUSED.lock().unwrap() = true; let _ = Command::new("ubus").args(["call","mediaplayer",
            "player_play_operation", "{\"action\":\"pause\"}"]).output(); }
        "resume" => { *USER_PAUSED.lock().unwrap() = false; let _ = Command::new("ubus").args(["call","mediaplayer",
            "player_play_operation", "{\"action\":\"play\"}"]).output(); }
        "stop" => {
            let _ = Command::new("ubus").args(["call","mediaplayer",
                "player_play_operation", "{\"action\":\"stop\"}"]).output();
            *CURRENT.lock().unwrap() = None;
            *FROZEN.lock().unwrap() = None;
        }
        "next" => forward_native("下一首"),
        "prev" => forward_native("上一首"),
        "toggle" => {
            let st = status();
            control(if st["playing"].as_bool().unwrap_or(false) { "pause" } else { "resume" });
        }
        "loop" => { let mut l = LOOP.lock().unwrap(); *l = !*l; }
        _ => {}
    }
}

pub fn play_query(query: &str) -> String { play_music(query) }

pub fn seek(offset: u64) {
    let cur = CURRENT.lock().unwrap().clone();
    if let Some((title, artist, dur, _, id)) = cur {
        if let Some((base, user, pass)) = nav_cfg() {
            let url = format!(
                "{base}/rest/stream?id={}&u={}&p={}&v=1.16.1&c=xiaoai-agent&format=mp3&maxBitRate=192&timeOffset={offset}",
                urlenc(&id), urlenc(&user), urlenc(&pass));
            if play_url(&url) {
                *CURRENT.lock().unwrap() =
                    Some((title, artist, dur, now_s().saturating_sub(offset), id));
            }
        }
    }
}

