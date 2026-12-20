//! LLM 调用：OpenAI 兼容 /chat/completions，多 provider fallback。
use crate::config::Config;
use crate::tools;
use serde_json::{json, Value};
use std::time::Duration;

pub struct LlmReply {
    pub message: Value,
    pub model_used: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

pub fn call_llm_plain(cfg: &Config, messages: &[Value]) -> Result<LlmReply, String> {
    call_llm_inner(cfg, messages, false)
}
pub fn call_llm(cfg: &Config, messages: &[Value]) -> Result<LlmReply, String> {
    call_llm_inner(cfg, messages, true)
}
fn call_llm_inner(cfg: &Config, messages: &[Value], with_tools: bool) -> Result<LlmReply, String> {
    let mut last_err = String::new();
    for (provider, model) in cfg.current_models() {
        let p = &cfg.providers[&provider];
        let body = json!({
            "model": model,
            "messages": messages,
            "max_tokens": if with_tools { 600 } else { 100 },
        });
        let mut body = body;
        if with_tools { body["tools"] = tools::tool_defs(); }
        let url = format!("{}/chat/completions", p.base_url.trim_end_matches('/'));
        let resp = ureq::post(&url)
            .set("Content-Type", "application/json")
            .set("Authorization", &format!("Bearer {}", p.api_key))
            .timeout(Duration::from_secs(60))
            .send_json(body);
        match resp {
            Ok(r) => match r.into_json::<Value>() {
                Ok(data) => {
                    let usage = &data["usage"];
                    return Ok(LlmReply {
                        message: data["choices"][0]["message"].clone(),
                        model_used: format!("{provider}/{model}"),
                        prompt_tokens: usage["prompt_tokens"].as_u64().unwrap_or(0),
                        completion_tokens: usage["completion_tokens"].as_u64().unwrap_or(0),
                    });
                }
                Err(e) => {
                    last_err = e.to_string();
                    eprintln!("LLM {provider}/{model} bad json: {e}");
                }
            },
            Err(e) => {
                last_err = e.to_string();
                eprintln!("LLM {provider}/{model} failed: {e}");
            }
        }
    }
    Err(format!("all models failed: {last_err}"))
}

/// 意图分类：主模型、无上下文，只回 native/agent。失败返回 None。
pub fn classify_native(cfg: &Config, text: &str) -> Option<bool> {
    let (provider, model) = cfg.current_models().into_iter().next()?;
    let p = &cfg.providers[&provider];
    let body = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": "判断用户指令由谁处理。原厂处理：智能家居控制、闹钟提醒、天气查询、原厂音乐播放控制。助手处理：闲聊问答、点歌播放、查信息、其他一切。只回复一个词：native 或 agent。"},
            {"role": "user", "content": text}
        ],
        "max_tokens": 5,
        "temperature": 0,
    });
    let url = format!("{}/chat/completions", p.base_url.trim_end_matches('/'));
    let resp = ureq::post(&url)
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {}", p.api_key))
        .timeout(Duration::from_secs(3))
        .send_json(body)
        .ok()?;
    let data = resp.into_json::<Value>().ok()?;
    let out = data["choices"][0]["message"]["content"].as_str()?
        .trim().to_lowercase();
    if out.starts_with("native") { Some(true) }
    else if out.starts_with("agent") { Some(false) }
    else { None }
}
