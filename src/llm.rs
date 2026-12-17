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

pub fn call_llm(cfg: &Config, messages: &[Value]) -> Result<LlmReply, String> {
    let mut last_err = String::new();
    for (provider, model) in cfg.current_models() {
        let p = &cfg.providers[&provider];
        let body = json!({
            "model": model,
            "messages": messages,
            "tools": tools::tool_defs(),
            "max_tokens": 600,
        });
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
