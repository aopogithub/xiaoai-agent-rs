//! 语音助手 Rust 版：单二进制跑在小爱音箱上。
//! 架构：原厂唤醒/ASR -> 钩子截获识别文本 -> 本程序 LLM+工具循环
//! -> 原厂 TTS 播报 / mediaplayer 点歌。
mod agent;
mod console;
mod instruction;
mod memory_extract;
mod config;
mod llm;
mod music;
mod plugins;
mod tools;

use std::io::{BufRead, Write};

fn main() {
    plugins::start_enabled_services();
    // 邮件等插件通知队列：LLM 过滤压缩后 TTS 播报
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(20));
        let dir = plugins::plugins_dir();
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let q = e.path().join("notify.jsonl");
            let Ok(content) = std::fs::read_to_string(&q) else { continue };
            if content.trim().is_empty() { continue; }
            let _ = std::fs::remove_file(&q);
            let cfg = config::Config::load(&config_path());
            let prompt = format!(
                "以下是刚收到的新邮件（JSON，每行一封）。只挑重要的（真人来信、工作、账单、快递、验证码、安全提醒），                 忽略广告、订阅、系统通知。若没有重要的，只回复 SKIP。                 若有，用一两句话口语化播报梗概：谁发的、什么事。不要念全文。\n{content}");
            let msgs = vec![serde_json::json!({"role":"user","content":prompt})];
            eprintln!("[mail] 收到通知 {} 字节", content.len());
            match llm::call_llm_plain(&cfg, &msgs) {
                Ok(r) => {
                    let t = r.message["content"].as_str().unwrap_or("").trim().to_string();
                    if !t.is_empty() && t != "SKIP" {
                        eprintln!("[mail] 播报: {t}");
                        instruction::speak(&t);
                    } else {
                        eprintln!("[mail] 过滤跳过: {t}");
                    }
                }
                Err(e) => eprintln!("[mail] LLM 失败: {e}"),
            }
        }
    });
    let args: Vec<String> = std::env::args().collect();
    let cfg_path = std::env::var("XIAODU_CONFIG").unwrap_or_else(|_| "config.json".into());
    let cfg = config::Config::load(&cfg_path);
    let mut agent = agent::Agent::new(cfg);
    if std::env::var("XIAODU_NO_CONSOLE").is_err() {
        let con = console::Console {
            config_path: cfg_path.clone(),
            memory_path: std::env::var("XIAODU_MEMORY").unwrap_or_else(|_| "memory.md".into()),
            history_path: std::env::var("XIAODU_HISTORY").unwrap_or_else(|_| "history.jsonl".into()),
            start_time: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            login_fails: std::sync::Mutex::new(Vec::new()),
        };
        let port: u16 = std::env::var("XIAODU_CONSOLE_PORT")
            .ok().and_then(|v| v.parse().ok()).unwrap_or(18802);
        std::thread::spawn(move || con.serve(port));
    }

    // 守护模式：控制台 + instruction.log 监听
    if args.iter().any(|a| a == "--serve") {
        let history_path = std::env::var("XIAODU_HISTORY")
            .unwrap_or_else(|_| "history.jsonl".into());
        // memory extract scheduler：每天 03:00 提炼长期记忆
        {
            let hp = history_path.clone();
            std::thread::spawn(move || {
                let mut last_day = String::new();
                loop {
                    let now = chrono_now();
                    if now.1 == 3 && now.2 == 0 && last_day != now.0 {
                        last_day = now.0.clone();
                        let cfg = config::Config::load(&config_path());
                        match memory_extract::extract(&cfg, &hp, &memory_path()) {
                            Ok(n) => eprintln!("memory extract added {n}"),
                            Err(e) => eprintln!("memory extract failed: {e}"),
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_secs(30));
                }
            });
        }
        {
            std::thread::spawn(move || {
                let mut last = String::new();
                loop {
                    let now = chrono_now();
                    let hm = format!("{:02}:{:02}", now.1, now.2);
                    if last != hm {
                        last = hm.clone();
                        for (time, cmd, speak, plug) in plugins::schedules() {
                            if time == hm {
                                let out = plugins::run_schedule(&plug, &cmd);
                                eprintln!("plugin schedule {time}: {out}");
                                if speak && !out.is_empty() {
                                    instruction::speak(&out);
                                }
                            }
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_secs(20));
                }
            });
        }
        std::thread::spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if let Some(reply) = plugins::session_timeout() {
                eprintln!("plugin session timeout");
                instruction::speak(&reply);
            }
        });
        instruction::monitor(|heard| {
            let text = &heard.text;
            eprintln!("heard: {text}");
            let t0 = std::time::Instant::now();
            // 家电/场景原厂云端已执行，agent 只确认，不走 LLM
            let cfg = config::Config::load(&config_path());
            if !cfg.enabled {
                eprintln!("agent disabled, native xiaoai");
                return;
            }
            if music::local_active() && ["暂停", "继续播放", "停止播放", "停了吧", "继续放"].iter().any(|w| text.contains(w)) {
                eprintln!("local control: {text}");
                if text.contains("暂停") { music::control("pause"); }
                else if text.contains("继续") { music::control("resume"); }
                else { music::control("stop"); }
                return;
            }
            let reply = match &heard.native_done {
                Some(done) => {
                    eprintln!("native pass, agent silent");
                    agent.note_native(text);
                    done.clone()
                }
                None => {
                    if let Some(r) = plugins::session_handle(&cfg, text) {
                        eprintln!("plugin session");
                        agent.last_model = "plugin".into();
                        agent.last_tools = vec!["session".into()];
                        agent.last_prompt_tokens = 0;
                        agent.last_completion_tokens = 0;
                        r
                    } else if let Some(r) = plugins::trigger(text) {
                        eprintln!("plugin trigger");
                        agent.last_model = "plugin".into();
                        agent.last_tools = vec!["plugin".into()];
                        agent.last_prompt_tokens = 0;
                        agent.last_completion_tokens = 0;
                        r
                    } else {
                    let r = agent.reply(text);
                    if r.contains("[闭嘴]") {
                        eprintln!("llm chose silence");
                        String::new()
                    } else { r }
                    }
                }
            };
            eprintln!("reply: {reply}");
            // 会话插件对话不进历史
            if agent.last_tools != vec!["session".to_string()] { record_history(&history_path, text, &reply, t0.elapsed().as_secs_f64(), agent.last_prompt_tokens, agent.last_completion_tokens, &agent.last_model, &agent.last_tools); }
            if reply.is_empty() { music::resume_after_wake(); }
            if !reply.is_empty() {
                if !reply.is_empty() {
                music::stop_native_if_pending();
                instruction::speak(&reply);
                music::flush_pending();
                music::resume_after_wake();
                if *tools::CONTINUE_LISTEN.lock().unwrap() {
                    *tools::CONTINUE_LISTEN.lock().unwrap() = false;
                    std::thread::spawn(|| {
                        for _ in 0..80 {
                            if !std::path::Path::new("/tmp/xiaodu_agent_tts").exists() { break; }
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                        // 会话游戏：TTS 播完先播提示音，再开麦作答
                        // mediaplayer 只播 TTS 合成路径的文件：借一个合成路径覆写提示音
                        if plugins::session_active() {
                            eprintln!("beep: start");
                            if let Ok(o) = std::process::Command::new("ubus")
                                .args(["call", "mibrain", "text_to_speech", "{\"text\":\"x\",\"save\":1}"])
                                .output()
                            {
                                eprintln!("beep raw: {}", String::from_utf8_lossy(&o.stdout));
                                let out = String::from_utf8_lossy(&o.stdout).replace("\\/", "/");
                                if let Some(i) = out.find("/tmp/tts/") {
                                    let rest = &out[i..];
                                    if let Some(j) = rest.find(".mp3") {
                                        let path = &rest[..j + 4];
                                        eprintln!("beep: path={path} copy={:?}", std::fs::copy("/data/xiaoai-agent/beep.mp3", path));
                                        let payload = format!("{{\"url\":\"http://localhost:8888/{path}\",\"type\":1,\"media\":\"mibrain\"}}");
                                        let _ = std::process::Command::new("ubus")
                                            .args(["call", "mediaplayer", "player_play_url", &payload])
                                            .output();
                                    }
                                }
                            }
                            std::thread::sleep(std::time::Duration::from_millis(600));
                        }
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        let _ = std::process::Command::new("ubus")
                            .args(["call", "pnshelper", "event_notify", "{\"src\":1,\"event\":0}"])
                            .output();
                        plugins::session_touch();
                    });
                }
            }
            }
        });
        return;
    }
    // 命令行参数直接当一句话（测试用）
    if args.len() > 1 {
        let text = args[1..].join(" ");
        println!("{}", agent.reply(&text));
        return;
    }
    // 交互模式：stdin 一行一句（钩子接入前的测试入口）
    let stdin = std::io::stdin();
    print!("助手> ");
    let _ = std::io::stdout().flush();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let text = line.trim();
        if !text.is_empty() {
            println!("{}", agent.reply(text));
        }
        print!("助手> ");
        let _ = std::io::stdout().flush();
    }
}

fn record_history(path: &str, user: &str, reply: &str, latency_s: f64, pt: u64, ct: u64, model: &str, tools: &[String]) {
    use std::io::Write;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    // 本地时间（UTC+8）格式化
    let t = now + 8 * 3600;
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    let (mut y, mut rem) = (1970, days);
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let dy = if leap { 366 } else { 365 };
        if rem < dy { break; }
        rem -= dy; y += 1;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let mdays = [31, if leap {29} else {28}, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut m = 0;
    while rem >= mdays[m] { rem -= mdays[m]; m += 1; }
    let time = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        y, m + 1, rem + 1, secs / 3600, secs % 3600 / 60, secs % 60);
    let entry = serde_json::json!({
        "time": time, "user": user, "reply": reply,
        "model": if model.is_empty() { "native" } else { model },
        "prompt_tokens": pt, "completion_tokens": ct,
        "latency_s": (latency_s * 10.0).round() / 10.0, "tools": tools,
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
        let _ = writeln!(f, "{entry}");
    }
    // 累计 token 独立计数器（不受历史滚动删除影响）
    {
        let counter_path = format!("{path}.tokens");
        let (mut ap, mut ac) = std::fs::read_to_string(&counter_path)
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
            .map(|v| (v["prompt"].as_u64().unwrap_or(0), v["completion"].as_u64().unwrap_or(0)))
            .unwrap_or((0, 0));
        ap += pt; ac += ct;
        let _ = std::fs::write(&counter_path,
            serde_json::json!({"prompt": ap, "completion": ac}).to_string());
    }
    // 日统计独立文件（图表用，不受历史滚动影响）
    {
        let daily_path = format!("{path}.daily");
        let mut daily: serde_json::Map<String, serde_json::Value> =
            std::fs::read_to_string(&daily_path).ok()
                .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
        let date = &time[..10];
        let cur = daily.get(date).and_then(|v| v.as_u64()).unwrap_or(0);
        daily.insert(date.to_string(), serde_json::json!(cur + pt + ct));
        // 只留最近 60 天
        if daily.len() > 60 {
            let mut keys: Vec<String> = daily.keys().cloned().collect();
            keys.sort();
            for k in keys[..keys.len() - 60].to_vec() { daily.remove(&k); }
        }
        let _ = std::fs::write(&daily_path, serde_json::Value::Object(daily).to_string());
    }
    // 只保留最近 1000 条
    if let Ok(content) = std::fs::read_to_string(path) {
        let lines: Vec<&str> = content.lines().collect();
        if lines.len() > 1000 {
            let keep = lines[lines.len() - 1000..].join("
") + "
";
            let tmp = format!("{path}.tmp");
            if std::fs::write(&tmp, keep).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }
}

fn config_path() -> String {
    std::env::var("XIAODU_CONFIG").unwrap_or_else(|_| "config.json".into())
}
fn memory_path() -> String {
    std::env::var("XIAODU_MEMORY").unwrap_or_else(|_| "memory.md".into())
}
/// (日期字符串, 小时, 分钟) 本地时间，经 date 命令取（音箱时区）
fn chrono_now() -> (String, u32, u32) {
    let out = std::process::Command::new("date")
        .arg("+%Y-%m-%d %H %M").output();
    if let Ok(o) = out {
        let t = String::from_utf8_lossy(&o.stdout).to_string();
        let parts: Vec<&str> = t.split_whitespace().collect();
        if parts.len() == 3 {
            return (parts[0].to_string(),
                    parts[1].parse().unwrap_or(0),
                    parts[2].parse().unwrap_or(0));
        }
    }
    (String::new(), 0, 0)
}
