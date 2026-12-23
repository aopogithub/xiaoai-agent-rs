//! 插件系统：plugins/<name>/plugin.json 声明触发词/LLM工具/定时任务。
//! 命令在插件目录下 sh -c 执行，环境变量 PLUGIN_TEXT（原话）/PLUGIN_ARGS（工具参数JSON），
//! stdout 即回复。每次调用重新扫描目录，装/改插件不用重启。
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn plugins_dir() -> PathBuf {
    std::env::var("XIAODU_PLUGINS").map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("plugins"))
}

pub struct Plugin {
    pub dir: PathBuf,
    pub manifest: Value,
}

pub fn load() -> Vec<Plugin> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(plugins_dir()) else { return out };
    for e in rd.flatten() {
        let dir = e.path();
        let Ok(s) = std::fs::read_to_string(dir.join("plugin.json")) else { continue };
        let Ok(m) = serde_json::from_str::<Value>(&s) else { continue };
        if m["enabled"].as_bool() == Some(false) { continue; }
        out.push(Plugin { dir, manifest: m });
    }
    out.sort_by_key(|p| p.manifest["name"].as_str().unwrap_or("").to_string());
    out
}

fn run(p: &Plugin, command: &str, text: &str, args: &Value) -> String {
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.arg("-c").arg(command)
        .current_dir(&p.dir)
        .env("PLUGIN_TEXT", text)
        .env("PLUGIN_ARGS", args.to_string());
    // 插件配置注入 PLUGIN_<KEY> 环境变量
    if let Ok(cs) = std::fs::read_to_string(p.dir.join("config.json")) {
        if let Ok(cv) = serde_json::from_str::<Value>(&cs) {
            if let Some(obj) = cv.as_object() {
                for (k, v) in obj {
                    cmd.env(format!("PLUGIN_{}", k.to_uppercase()),
                            v.as_str().unwrap_or(""));
                }
            }
        }
    }
    let out = cmd.output();
    match out {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if s.is_empty() && !o.status.success() {
                format!("插件执行失败：{}", String::from_utf8_lossy(&o.stderr).trim())
            } else { s }
        }
        Err(e) => format!("插件启动失败：{e}"),
    }
}

/// 触发词拦截：命中返回回复（空串=已处理但不说话），未命中 None
pub fn trigger(text: &str) -> Option<String> {
    for p in load() {
        if let Some(trigs) = p.manifest["triggers"].as_array() {
            for t in trigs {
                if let Some(m) = t["match"].as_str() {
                    if !m.is_empty() && text.contains(m) {
                        let cmd = t["command"].as_str().unwrap_or("");
                        let out = if cmd.is_empty() { String::new() }
                            else { run(&p, cmd, text, &json!({})) };
                        if let Some(r) = t["reply"].as_str() {
                            return Some(r.to_string());
                        }
                        return Some(out);
                    }
                }
            }
        }
    }
    None
}

/// 插件声明的 LLM 工具定义（名字加 plugin_ 前缀防冲突）
pub fn tool_defs() -> Vec<Value> {
    let mut out = Vec::new();
    for p in load() {
        if let Some(tools) = p.manifest["tools"].as_array() {
            for t in tools {
                let name = t["name"].as_str().unwrap_or("");
                if name.is_empty() { continue; }
                out.push(json!({
                    "type": "function",
                    "function": {
                        "name": format!("plugin_{name}"),
                        "description": t["description"].as_str().unwrap_or(""),
                        "parameters": t.get("parameters").cloned()
                            .unwrap_or_else(|| json!({"type":"object","properties":{}})),
                    }
                }));
            }
        }
    }
    out
}

pub fn run_tool(name: &str, args: &Value) -> Option<String> {
    let short = name.strip_prefix("plugin_")?;
    for p in load() {
        if let Some(tools) = p.manifest["tools"].as_array() {
            for t in tools {
                if t["name"].as_str() == Some(short) {
                    return Some(run(&p, t["command"].as_str().unwrap_or(""), "", args));
                }
            }
        }
    }
    None
}

/// 定时任务：time "HH:MM"，到点执行，speak=true 时播报 stdout
pub fn schedules() -> Vec<(String, String, bool, Plugin)> {
    let mut out = Vec::new();
    for p in load() {
        if let Some(ss) = p.manifest["schedules"].as_array() {
            for s in ss {
                if let (Some(time), Some(cmd)) = (s["time"].as_str(), s["command"].as_str()) {
                    out.push((time.to_string(), cmd.to_string(),
                              s["speak"].as_bool().unwrap_or(false),
                              Plugin { dir: p.dir.clone(), manifest: p.manifest.clone() }));
                }
            }
        }
    }
    out
}

pub fn run_schedule(p: &Plugin, command: &str) -> String {
    run(p, command, "", &json!({}))
}

/// 控制台列表（含禁用）
fn dir_size(dir: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if let Ok(md) = e.metadata() {
                total += if md.is_dir() { dir_size(&e.path()) } else { md.len() };
            }
        }
    }
    total
}

pub fn list_all() -> Value {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(plugins_dir()) {
        for e in rd.flatten() {
            let dir = e.path();
            if let Ok(s) = std::fs::read_to_string(dir.join("plugin.json")) {
                if let Ok(m) = serde_json::from_str::<Value>(&s) {
                    out.push(json!({
                        "dir": dir.file_name().unwrap_or_default().to_string_lossy(),
                        "name": m["name"], "description": m["description"],
                        "enabled": m["enabled"].as_bool().unwrap_or(true),
                        "size_bytes": dir_size(&dir),
                        "triggers": m["triggers"], "tools": m["tools"],
                        "schedules": m["schedules"], "config": m["config"],
                    }));
                }
            }
        }
    }
    json!(out)
}

/// 开启前检查必填配置，返回缺失字段的 label 列表
pub fn missing_required(dir_name: &str) -> Vec<String> {
    let mut missing = Vec::new();
    let Ok(ms) = std::fs::read_to_string(
        plugins_dir().join(dir_name).join("plugin.json")) else { return missing };
    let Ok(m) = serde_json::from_str::<Value>(&ms) else { return missing };
    let cfg = get_config(dir_name);
    if let Some(fields) = m["config"].as_array() {
        for f in fields {
            if f["required"].as_bool() == Some(true) {
                let key = f["key"].as_str().unwrap_or("");
                if cfg[key].as_str().unwrap_or("").trim().is_empty() {
                    missing.push(f["label"].as_str().unwrap_or(key).to_string());
                }
            }
        }
    }
    missing
}

pub fn set_enabled(dir_name: &str, enabled: bool) -> bool {
    if dir_name.contains('/') || dir_name.contains("..") { return false; }
    let path = plugins_dir().join(dir_name).join("plugin.json");
    let Ok(s) = std::fs::read_to_string(&path) else { return false };
    let Ok(mut m) = serde_json::from_str::<Value>(&s) else { return false };
    m["enabled"] = json!(enabled);
    let ok = std::fs::write(&path,
        serde_json::to_string_pretty(&m).unwrap_or_default()).is_ok();
    if ok && service_info(dir_name).is_some() {
        if enabled { start_service(dir_name); } else { stop_service(dir_name); }
    }
    ok
}

pub fn get_config(dir_name: &str) -> Value {
    if dir_name.contains('/') || dir_name.contains("..") { return json!({}); }
    std::fs::read_to_string(plugins_dir().join(dir_name).join("config.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}))
}

pub fn set_config(dir_name: &str, values: &Value) -> bool {
    if dir_name.contains('/') || dir_name.contains("..") { return false; }
    let path = plugins_dir().join(dir_name).join("config.json");
    std::fs::write(&path, serde_json::to_string_pretty(values).unwrap_or_default()).is_ok()
}

pub fn delete(dir_name: &str) -> bool {
    if dir_name.contains('/') || dir_name.contains("..") || dir_name.is_empty() {
        return false;
    }
    stop_service(dir_name);
    std::fs::remove_dir_all(plugins_dir().join(dir_name)).is_ok()
}

/// 使用说明：优先 README.md，其次 manifest 的 readme 字段
pub fn readme(dir_name: &str) -> String {
    if dir_name.contains('/') || dir_name.contains("..") { return String::new(); }
    let dir = plugins_dir().join(dir_name);
    if let Ok(s) = std::fs::read_to_string(dir.join("README.md")) {
        return s;
    }
    if let Ok(s) = std::fs::read_to_string(dir.join("plugin.json")) {
        if let Ok(m) = serde_json::from_str::<Value>(&s) {
            return m["readme"].as_str().unwrap_or("").to_string();
        }
    }
    String::new()
}

const GITEE_API: &str =
    "https://gitee.com/api/v5/repos/fanao/xiaoai-agent-rs/contents/plugins?ref=master";
const GITEE_RAW: &str =
    "https://gitee.com/fanao/xiaoai-agent-rs/raw/master/plugins";

fn http_get(url: &str) -> Result<String, String> {
    ureq::get(url).timeout(std::time::Duration::from_secs(20))
        .call().map_err(|e| e.to_string())?
        .into_string().map_err(|e| e.to_string())
}

/// Gitee 仓库 plugins/ 下可用插件列表
pub fn available() -> Result<Value, String> {
    let body = http_get(GITEE_API)?;
    let items: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let installed: Vec<String> = list_all().as_array().map(|a| a.iter()
        .filter_map(|p| p["dir"].as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    let mut out = Vec::new();
    if let Some(arr) = items.as_array() {
        for it in arr {
            if it["type"].as_str() != Some("dir") { continue; }
            let dir = it["name"].as_str().unwrap_or("").to_string();
            let manifest: Value = http_get(&format!("{GITEE_RAW}/{dir}/plugin.json"))
                .ok()
                .and_then(|b| serde_json::from_str(&b).ok())
                .unwrap_or_else(|| json!({}));
            out.push(json!({
                "dir": dir,
                "name": manifest["name"], "description": manifest["description"],
                "installed": installed.contains(&dir),
            }));
        }
    }
    Ok(json!(out))
}

/// 从 Gitee 安装插件到本地 plugins/<dir>/
pub fn install(dir_name: &str) -> Result<(), String> {
    if dir_name.contains('/') || dir_name.contains("..") || dir_name.is_empty() {
        return Err("非法插件名".into());
    }
    let body = http_get(&format!(
        "https://gitee.com/api/v5/repos/fanao/xiaoai-agent-rs/contents/plugins/{dir_name}?ref=master"))?;
    let items: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let dest = plugins_dir().join(dir_name);
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    if let Some(arr) = items.as_array() {
        for it in arr {
            if it["type"].as_str() != Some("file") { continue; }
            let name = it["name"].as_str().unwrap_or("");
            if name.is_empty() || name.contains('/') { continue; }
            // 不下载源码文件
            if [".c",".h",".rs",".go",".cpp",".java"].iter().any(|e| name.ends_with(e)) { continue; }
            let url = it["download_url"].as_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("{GITEE_RAW}/{dir_name}/{name}"));
            let resp = ureq::get(&url).timeout(std::time::Duration::from_secs(60))
                .call().map_err(|e| e.to_string())?;
            let mut buf = Vec::new();
            use std::io::Read;
            resp.into_reader().take(20 * 1024 * 1024)
                .read_to_end(&mut buf).map_err(|e| e.to_string())?;
            let path = dest.join(name);
            std::fs::write(&path, &buf).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path,
                    std::fs::Permissions::from_mode(0o755));
            }
        }
    }
    // 安装完默认禁用，用户配置好再手动开启
    let mpath = dest.join("plugin.json");
    if let Ok(ms) = std::fs::read_to_string(&mpath) {
        if let Ok(mut m) = serde_json::from_str::<Value>(&ms) {
            m["enabled"] = json!(false);
            let _ = std::fs::write(&mpath,
                serde_json::to_string_pretty(&m).unwrap_or_default());
        }
    }
    Ok(())
}

/// 服务型插件：manifest.service {command, port, page_title}
pub fn service_info(dir_name: &str) -> Option<(String, u16, String, bool, bool)> {
    if dir_name.contains('/') || dir_name.contains("..") { return None; }
    let ms = std::fs::read_to_string(
        plugins_dir().join(dir_name).join("plugin.json")).ok()?;
    let m: Value = serde_json::from_str(&ms).ok()?;
    let svc = &m["service"];
    Some((svc["command"].as_str()?.to_string(),
          svc["port"].as_u64()? as u16,
          svc["page_title"].as_str().unwrap_or("插件").to_string(),
          svc["path_prefix"].as_bool().unwrap_or(false),
          svc["theme_css"].as_bool().unwrap_or(true)))
}

fn pid_path(dir_name: &str) -> PathBuf {
    plugins_dir().join(dir_name).join(".service.pid")
}

pub fn start_service(dir_name: &str) {
    let Some((cmd, _port, _, _, _)) = service_info(dir_name) else { return };
    stop_service(dir_name);
    let dir = plugins_dir().join(dir_name);
    let log = || std::fs::OpenOptions::new().create(true).append(true)
        .open(dir.join("service.log"))
        .unwrap_or_else(|_| std::fs::File::create("/dev/null").unwrap());
    let mut c = Command::new("sh");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c.arg("-c").arg(format!("exec {cmd}")).current_dir(&dir);
    if let Some(obj) = get_config(dir_name).as_object() {
        for (k, v) in obj {
            if let Some(v) = v.as_str() {
                c.env(format!("PLUGIN_{}", k.to_uppercase()), v);
            }
        }
    }
    match c.stdout(std::process::Stdio::from(log()))
        .stderr(std::process::Stdio::from(log())).spawn()
    {
        Ok(child) => {
            let _ = std::fs::write(pid_path(dir_name), child.id().to_string());
            eprintln!("[plugins] 服务 {dir_name} 已启动 pid={}", child.id());
        }
        Err(e) => eprintln!("[plugins] 服务 {dir_name} 启动失败: {e}"),
    }
}

pub fn stop_service(dir_name: &str) {
    if let Ok(pid) = std::fs::read_to_string(pid_path(dir_name)) {
        let pid = pid.trim();
        if !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit()) {
            let _ = Command::new("sh").arg("-c")
                .arg(format!("kill -TERM -{pid} 2>/dev/null; kill {pid} 2>/dev/null; sleep 1; kill -KILL -{pid} 2>/dev/null; kill -9 {pid} 2>/dev/null"))
                .status();
        }
        let _ = std::fs::remove_file(pid_path(dir_name));
    }
}

/// agent 启动时拉起所有已启用的服务插件
pub fn start_enabled_services() {
    if let Some(arr) = list_all().as_array() {
        for p in arr {
            let dir = p["dir"].as_str().unwrap_or("");
            if p["enabled"].as_bool() == Some(true)
                && service_info(dir).is_some() {
                start_service(dir);
            }
        }
    }
}

/// 已启用且带页面的服务插件（供控制台菜单）
pub fn page_plugins() -> Value {
    let mut out = Vec::new();
    if let Some(arr) = list_all().as_array() {
        for p in arr {
            let dir = p["dir"].as_str().unwrap_or("");
            if p["enabled"].as_bool() != Some(true) { continue; }
            if let Some((_c, port, title, _pp, _tc)) = service_info(dir) { if port == 0 { continue; }
                out.push(json!({"dir": dir, "title": title, "port": port}));
            }
        }
    }
    json!(out)
}

// ---- 会话型插件：触发词进入会话，后续每句路由给插件，超时/退出词结束 ----
pub struct Session {
    dir: PathBuf,
    manifest: Value,
    last_reply: String,
    last_activity: std::time::Instant,
    armed: bool,
}
pub static SESSION: std::sync::Mutex<Option<Session>> = std::sync::Mutex::new(None);

pub fn session_active() -> bool { SESSION.lock().unwrap().is_some() }

fn session_reply(cfg: &crate::config::Config, sess: &Session, text: &str) -> String {
    let s = &sess.manifest["session"];
    if let Some(cmd) = s["command"].as_str() {
        if !cmd.is_empty() {
            let p = Plugin { dir: sess.dir.clone(), manifest: sess.manifest.clone() };
            let result = run(&p, cmd, text, &json!({"last": sess.last_reply}));
            // polish：程序出结果，LLM 只润色说法；失败用原句
            if let Some(pp) = s["polish"].as_str() {
                if !pp.is_empty() && !result.is_empty() {
                    let prompt = pp.replace("{result}", &result).replace("{text}", text);
                    let msgs = vec![json!({"role": "user", "content": prompt})];
                    if let Ok(r) = crate::llm::call_llm_plain(cfg, &msgs) {
                        let out = r.message["content"].as_str().unwrap_or("").trim().to_string();
                        if !out.is_empty() { return out; }
                    }
                }
            }
            return result;
        }
    }
    let prompt = s["prompt"].as_str().unwrap_or("")
        .replace("{text}", text).replace("{last}", &sess.last_reply);
    let msgs = vec![json!({"role": "user", "content": prompt})];
    match crate::llm::call_llm_plain(cfg, &msgs) {
        Ok(r) => r.message["content"].as_str().unwrap_or("").trim().to_string(),
        Err(_) => "我卡住了，你再说一次。".to_string(),
    }
}

/// 会话处理：命中返回回复，未命中 None。回复后自动续听（退出除外）
pub fn session_handle(cfg: &crate::config::Config, text: &str) -> Option<String> {
    let mut guard = SESSION.lock().unwrap();
    if let Some(sess) = guard.as_mut() {
        let exit_words: Vec<String> = sess.manifest["session"]["exit_words"].as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(|x| x.to_string())).collect())
            .unwrap_or_default();
        if exit_words.iter().any(|w| text.contains(w.as_str())) {
            let mut reply = sess.manifest["session"]["exit_reply"].as_str()
                .unwrap_or("好的，游戏结束。").to_string();
            if let Some(ec) = sess.manifest["session"]["end_command"].as_str() {
                let p = Plugin { dir: sess.dir.clone(), manifest: sess.manifest.clone() };
                let out = run(&p, ec, text, &json!({}));
                if !out.is_empty() { reply = format!("{reply}{out}"); }
            }
            *guard = None;
            end_native_session();
            return Some(reply);
        }
        sess.last_activity = std::time::Instant::now();
        let reply = session_reply(cfg, sess, text);
        sess.last_reply = reply.clone();
        sess.last_activity = std::time::Instant::now();
        sess.armed = false;
        *crate::tools::CONTINUE_LISTEN.lock().unwrap() = true;
        return Some(reply);
    }
    for p in load() {
        let s = &p.manifest["session"];
        if let Some(trig) = s["trigger"].as_str() {
            if !trig.is_empty() && text.contains(trig) {
                let mut sess = Session { dir: p.dir.clone(), manifest: p.manifest.clone(),
                    last_reply: String::new(), last_activity: std::time::Instant::now(), armed: false };
                let reply = session_reply(cfg, &sess, text);
                let reply = match s["start_reply"].as_str() {
                    Some(start) if !start.is_empty() => format!("{start}{reply}"),
                    _ => reply,
                };
                sess.last_reply = reply.clone();
                sess.last_activity = std::time::Instant::now();
                *guard = Some(sess);
                end_native_session();
                *crate::tools::CONTINUE_LISTEN.lock().unwrap() = true;
                return Some(reply);
            }
        }
    }
    None
}

/// 超时检查：超时结束会话并返回退出语
pub fn session_timeout() -> Option<String> {
    let mut guard = SESSION.lock().unwrap();
    let sess = guard.as_ref()?;
    let timeout = config_timeout(&sess.dir)
        .unwrap_or_else(|| sess.manifest["session"]["timeout_secs"].as_u64().unwrap_or(10));
    if sess.armed && sess.last_activity.elapsed().as_secs() >= timeout {
        let mut reply = sess.manifest["session"]["timeout_reply"].as_str()
            .or_else(|| sess.manifest["session"]["exit_reply"].as_str())
            .unwrap_or("好的，游戏结束。").to_string();
        if let Some(ec) = sess.manifest["session"]["end_command"].as_str() {
            let p = Plugin { dir: sess.dir.clone(), manifest: sess.manifest.clone() };
            let out = run(&p, ec, "", &json!({}));
            if !out.is_empty() { reply = format!("{reply}{out}"); }
        }
        *guard = None;
        end_native_session();
        return Some(reply);
    }
    None
}

fn config_timeout(dir: &Path) -> Option<u64> {
    let cs = std::fs::read_to_string(dir.join("config.json")).ok()?;
    let cv: Value = serde_json::from_str(&cs).ok()?;
    cv["timeout_secs"].as_str()?.trim().parse().ok()
}

/// 续听唤醒发出时重置超时计时（TTS 播报时间不算作答时间）
pub fn session_touch() {
    if let Some(sess) = SESSION.lock().unwrap().as_mut() {
        sess.last_activity = std::time::Instant::now();
        sess.armed = true;
    }
}

/// 结束原厂云端会话（防原厂技能在后台继续跑，如原厂成语接龙）
pub fn end_native_session() {
    let _ = Command::new("ubus")
        .args(["call", "pnshelper", "event_notify", "{\"src\":3,\"event\":6}"])
        .output();
}
