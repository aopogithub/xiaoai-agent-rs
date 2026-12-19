//! Agent 核心：系统提示 + 历史 + 工具循环。
use crate::config::Config;
use crate::{llm, tools};
use serde_json::{json, Value};

pub const MAX_TOOL_ROUNDS: usize = 5;
pub const CONTEXT_CHAR_BUDGET: usize = 16000;
pub const HISTORY_KEEP: usize = 16;

pub const SYSTEM_PROMPT: &str = concat!(
    "你是主人范傲的语音助手，通过小爱音箱对话，运行在音箱上。",
    "回复口语化简短，纯文本，不要 markdown、列表、链接、表情符号，一般三句话以内。数字转汉语读法：1000 读一千、10000 读一万、100000 读十万，不要逐位读零。",
    "需要执行操作或查信息时用 exec 跑 shell 命令，先做完再汇报要点，",
    "输出太长只说关键信息；危险或不可逆操作先问主人确认。",
    "主人要播放任何内容（歌曲、古诗词朗诵、有声书、小说、相声、评书、故事、广播等）都用 play_music 工具，本地没有会转发原厂播放，绝不要自己朗读/背诵原文代替播放；每次播放请求都必须重新调用 play_music，哪怕刚放过、刚停止或上下文里已经在放，也不能只口头说正在播放；开始播放后简单报名字；单曲循环用 set_loop。",
    "闹钟、提醒、家电控制由原厂执行，你只确认，不要用 exec 自己实现。",
    "主人明确要求你背诵/朗读短诗词时才凭记忆念，不要用 exec 查原文；",
    "记不全就读记得的部分并说明。"
);

pub struct Agent {
    cfg: Config,
    pub last_prompt_tokens: u64,
    pub last_completion_tokens: u64,
    pub last_model: String,
    pub last_tools: Vec<String>,
    /// (role, content) 对话历史，只留最近 HISTORY_KEEP 条
    history: Vec<(String, String)>,
    memory: String,
}

impl Agent {
    pub fn new(cfg: Config) -> Agent {
        let memory = std::fs::read_to_string(
            std::env::var("XIAODU_MEMORY").unwrap_or_else(|_| "memory.md".into()),
        )
        .unwrap_or_default()
        .trim()
        .to_string();
        Agent { cfg, history: Vec::new(), memory, last_prompt_tokens: 0, last_completion_tokens: 0, last_model: String::new(), last_tools: Vec::new() }
    }

    /// 记录原厂已处理的对话，供 LLM 上下文判断是否闭嘴
    pub fn note_native(&mut self, user_text: &str) {
        self.history.push(("user".into(), user_text.to_string()));
        self.history.push(("assistant".into(), "[原厂已处理]".into()));
        if self.history.len() > HISTORY_KEEP {
            let excess = self.history.len() - HISTORY_KEEP;
            self.history.drain(..excess);
        }
        self.last_prompt_tokens = 0;
        self.last_completion_tokens = 0;
        self.last_model.clear();
        self.last_tools.clear();
    }

    pub fn reply(&mut self, user_text: &str) -> String {
        let user_text = user_text.split("\n注意：").next().unwrap_or("").trim();
        // 每轮重读配置，控制台改提示词/模型即时生效
        self.cfg = Config::load(
            &std::env::var("XIAODU_CONFIG").unwrap_or_else(|_| "config.json".into()),
        );
        let mut system = self.cfg.system_prompt.clone()
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| SYSTEM_PROMPT.to_string());
        system.push_str("
闹钟、提醒、家电控制由原厂执行，你只确认，不要用 exec 自己实现。历史里的[原厂已处理]是系统标记，不是你说的话，回复里绝不要输出这个标记。");
        if !self.memory.is_empty() {
            system.push_str("\n你记住的关于主人的事：\n");
            system.push_str(&self.memory);
        }
        let mut messages: Vec<Value> = vec![json!({"role": "system", "content": system})];
        for (role, content) in &self.history {
            messages.push(json!({"role": role, "content": content}));
        }
        messages.push(json!({"role": "user", "content": user_text}));
        trim_context(&mut messages);

        self.last_tools.clear();
        self.last_prompt_tokens = 0;
        self.last_completion_tokens = 0;
        let mut reply = String::new();
        for _ in 0..=MAX_TOOL_ROUNDS {
            let r = match llm::call_llm(&self.cfg, &messages) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("LLM failed: {e}");
                    reply = "我这边连不上模型，稍后再试。".into();
                    break;
                }
            };
            self.last_prompt_tokens += r.prompt_tokens;
            self.last_completion_tokens += r.completion_tokens;
            self.last_model = r.model_used.clone();
            let msg = r.message;
            let tool_calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
            if tool_calls.is_empty() {
                reply = msg["content"].as_str().unwrap_or("").trim().to_string();
                break;
            }
            // 点歌快通道：只调了 play_music 时不走第二轮 LLM，直接报歌名
            if tool_calls.len() == 1
                && tool_calls[0]["function"]["name"].as_str() == Some("play_music") {
                let args: Value = tool_calls[0]["function"]["arguments"]
                    .as_str().and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_else(|| json!({}));
                self.last_tools.push("play_music".into());
                reply = tools::run_tool("play_music", &args);
                break;
            }
            messages.push(json!({
                "role": "assistant",
                "content": msg["content"],
                "tool_calls": tool_calls,
            }));
            for tc in &tool_calls {
                let name = tc["function"]["name"].as_str().unwrap_or("");
                let args: Value = tc["function"]["arguments"]
                    .as_str()
                    .and_then(|s| serde_json::from_str(s).ok())
                    .unwrap_or_else(|| json!({}));
                self.last_tools.push(name.to_string());
                let result = tools::run_tool(name, &args);
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": tc["id"].as_str().unwrap_or(""),
                    "content": result,
                }));
            }
            reply = "操作步骤太多，我先停一下，你再说具体一点。".into();
        }

        // 回复清洗：LLM 学历史标记时不许播出去
        if reply.contains("[原厂已处理]") || reply.contains("[闭嘴]") && reply.trim() != "[闭嘴]" {
            reply = reply.replace("[原厂已处理]", "").replace("[闭嘴]", "").trim().to_string();
            if reply.is_empty() {
                reply = if self.last_tools.iter().any(|t| t == "play_music") {
                    "好的，正在播放。".into()
                } else { "好的。".into() };
            }
        }
        // 点播兜底：LLM 只口头说播放没调工具时，强制真播放
        if !self.last_tools.iter().any(|t| t == "play_music") {
            let q = user_text.trim();
            for pre in ["播放", "放一下", "放首", "来首", "来一首", "我想听", "听一下"] {
                if let Some(rest) = q.strip_prefix(pre) {
                    let query = rest.trim().trim_matches('《').trim_matches('》').trim();
                    if !query.is_empty() && query.chars().count() <= 30 {
                        eprintln!("[guard] 点播兜底 play_music: {query}");
                        crate::music::play_music_defer(query, true);
                        self.last_tools.push("play_music".into());
                    }
                    break;
                }
            }
        }
        self.history.push(("user".into(), user_text.to_string()));
        self.history.push(("assistant".into(), reply.clone()));
        if self.history.len() > HISTORY_KEEP {
            let drop = self.history.len() - HISTORY_KEEP;
            self.history.drain(..drop);
        }
        reply
    }
}

fn trim_context(messages: &mut Vec<Value>) {
    let total = |msgs: &[Value]| -> usize {
        msgs.iter()
            .map(|m| m["content"].as_str().map(|s| s.chars().count()).unwrap_or(0))
            .sum()
    };
    while total(messages) > CONTEXT_CHAR_BUDGET && messages.len() > 2 {
        messages.remove(1); // 保留 system
    }
}
