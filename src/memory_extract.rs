//! 长期记忆提炼：水位线增量，只把未提炼过的新对话发给 LLM，
//! 已提炼永不重发（手动删改不会被加回）；失败不推进水位。
//! 提炼后顺手整理 memory.md（合并重复、去日期前缀、压缩），
//! 整理前备份，校验不过保留原文。
use crate::config::Config;
use crate::llm;
use serde_json::{json, Value};

fn state_path(history_path: &str) -> String {
    format!("{history_path}.extract-state")
}

fn read_watermark(history_path: &str) -> usize {
    std::fs::read_to_string(state_path(history_path))
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn llm_text(cfg: &Config, system: &str, user: &str) -> Result<String, String> {
    let messages = vec![
        json!({"role": "system", "content": system}),
        json!({"role": "user", "content": user}),
    ];
    let r = llm::call_llm(cfg, &messages)?;
    Ok(r.message["content"].as_str().unwrap_or("").trim().to_string())
}

/// 提炼一次，返回新增记忆条数
pub fn extract(cfg: &Config, history_path: &str, memory_path: &str) -> Result<usize, String> {
    let history = std::fs::read_to_string(history_path).unwrap_or_default();
    let lines: Vec<&str> = history.lines().collect();
    let watermark = read_watermark(history_path).min(lines.len());
    if watermark >= lines.len() {
        return Ok(0);
    }
    let mut convo = String::new();
    for line in &lines[watermark..] {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let user = v["user"].as_str().unwrap_or("");
        let reply = v["reply"].as_str().unwrap_or("");
        if user.is_empty() { continue; }
        convo.push_str(&format!("用户：{user}\n助手：{reply}\n"));
    }
    if convo.trim().is_empty() {
        let _ = std::fs::write(state_path(history_path), lines.len().to_string());
        return Ok(0);
    }
    let existing = std::fs::read_to_string(memory_path).unwrap_or_default();
    let prompt = format!(
        "已有长期记忆：\n{existing}\n\n新对话：\n{convo}\n\n\
         只提炼会改变以后回复的长期事实：姓名、家庭成员、住址城市、明确偏好、固定指令约定。严禁记录：问过什么问题、点过什么歌/诗词、测试语句、一次性请求、闲聊内容、「主人会问/会点/习惯问」这类行为流水账。拿不准就不记，宁缺毋滥。\
         已有记忆里有的不要重复。每条一行，不要编号，不要解释。\
         没有新信息只输出 NONE。"
    );
    let out = llm_text(cfg, "你是记忆提炼助手，只输出提炼结果。", &prompt)?;
    let mut added = 0;
    if out != "NONE" && !out.is_empty() {
        let mut mem = existing.clone();
        if !mem.is_empty() && !mem.ends_with('\n') { mem.push('\n'); }
        for line in out.lines() {
            let line = line.trim().trim_start_matches("- ").trim();
            if line.is_empty() || existing.contains(line) { continue; }
            mem.push_str(line);
            mem.push('\n');
            added += 1;
        }
        if added > 0 {
            std::fs::write(memory_path, &mem).map_err(|e| e.to_string())?;
            tidy(cfg, memory_path);
        }
    }
    // 成功才推进水位
    let _ = std::fs::write(state_path(history_path), lines.len().to_string());
    Ok(added)
}

/// 整理记忆：合并重复、去日期前缀、压缩；校验失败保留原文
fn tidy(cfg: &Config, memory_path: &str) {
    let mem = std::fs::read_to_string(memory_path).unwrap_or_default();
    if mem.lines().count() < 5 { return; }
    let prompt = format!(
        "整理下面的长期记忆：合并重复条目、去掉日期前缀、压缩冗余表述，删除流水账条目（问过什么、点过什么、测试语句、「主人会问/会点」类），只保留长期事实，\
         不要丢失任何事实，不要新增内容。每条一行，不要编号，不要解释。\n\n{mem}"
    );
    let Ok(out) = llm_text(cfg, "你是记忆整理助手，只输出整理结果。", &prompt) else {
        return;
    };
    let ratio = out.len() as f64 / mem.len().max(1) as f64;
    if out.is_empty() || !(0.3..=1.1).contains(&ratio) {
        eprintln!("memory tidy rejected ratio={ratio:.2}");
        return;
    }
    let _ = std::fs::write(format!("{memory_path}.bak"), &mem);
    let _ = std::fs::write(memory_path, format!("{}\n", out.trim()));
}
