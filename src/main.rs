//! 小度语音助手 Rust 版：单二进制跑在小爱音箱上。
//! 架构：原厂唤醒/ASR -> 钩子截获识别文本 -> 本程序 LLM+工具循环
//! -> 原厂 TTS 播报 / mediaplayer 点歌。
mod agent;
mod console;
mod config;
mod llm;
mod tools;

use std::io::{BufRead, Write};

fn main() {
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

    // 守护模式：只跑控制台（钩子接入后改事件循环）
    if args.iter().any(|a| a == "--serve") {
        loop { std::thread::sleep(std::time::Duration::from_secs(3600)); }
    }
    // 命令行参数直接当一句话（测试用）
    if args.len() > 1 {
        let text = args[1..].join(" ");
        println!("{}", agent.reply(&text));
        return;
    }
    // 交互模式：stdin 一行一句（钩子接入前的测试入口）
    let stdin = std::io::stdin();
    print!("小度> ");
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
        print!("小度> ");
        let _ = std::io::stdout().flush();
    }
}
