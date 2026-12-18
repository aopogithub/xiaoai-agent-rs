//! 配置：与 Python 版 config.json 同格式（providers / models 段），
//! 方便迁移。文件权限应为 600，含 API key。
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct Provider {
    #[serde(default, alias = "baseUrl")]
    pub base_url: String,
    #[serde(default, alias = "apiKey")]
    pub api_key: String,
    #[serde(default)]
    pub models: Vec<serde_json::Value>,
}

impl Provider {
    pub fn model_ids(&self) -> Vec<String> {
        self.models
            .iter()
            .filter_map(|m| match m {
                serde_json::Value::String(s) => Some(s.clone()),
                serde_json::Value::Object(o) => {
                    o.get("id").and_then(|v| v.as_str()).map(|s| s.to_string())
                }
                _ => None,
            })
            .collect()
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Config {
    /// 总开关：关=去掉钩子+不走 LLM，恢复原厂小爱
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub providers: HashMap<String, Provider>,
    /// [[provider, model], ...] 按 fallback 顺序；缺省用 DEFAULT_MODELS
    #[serde(default)]
    pub models: Option<Vec<(String, String)>>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    /// 米家控制例外：含这些词的指令不放行原厂，交给 LLM
    #[serde(default)]
    pub native_exceptions: Option<Vec<String>>,
    pub native_keywords: Option<Vec<String>>,
}

pub const DEFAULT_MODELS: &[(&str, &str)] = &[
    ("9router", "mycom"),
    ("nova", "sensenova-6.8-flash-lite"),
];

impl Config {
    pub fn load(path: &str) -> Config {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                eprintln!("config parse failed: {e}");
                Config::default()
            }),
            Err(e) => {
                eprintln!("config load failed ({path}): {e}");
                Config::default()
            }
        }
    }

    /// (provider, model) 列表，按 fallback 顺序，只保留已配置的 provider
    pub fn current_models(&self) -> Vec<(String, String)> {
        let models: Vec<(String, String)> = match &self.models {
            Some(m) => m.clone(),
            None => DEFAULT_MODELS
                .iter()
                .map(|(p, m)| (p.to_string(), m.to_string()))
                .collect(),
        };
        models
            .into_iter()
            .filter(|(p, _)| self.providers.contains_key(p))
            .collect()
    }
}

fn default_true() -> bool { true }
