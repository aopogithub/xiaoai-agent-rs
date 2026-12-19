//! Web 控制台：精简版（总览/对话历史/模型配置/长期记忆/音箱服务）。
//! 密码登录与 Python 版同格式（pbkdf2$salt$hex，20 万轮），
//! 会话 cookie 为 HMAC-SHA256 签名，30 天。
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Response, Server};

type HmacSha256 = Hmac<Sha256>;

pub struct Console {
    pub config_path: String,
    pub memory_path: String,
    pub history_path: String,
    pub start_time: u64,
    pub login_fails: Mutex<Vec<(String, u64)>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

fn pbkdf2_sha256(password: &[u8], salt: &[u8], rounds: u32) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(password).unwrap();
    mac.update(salt);
    mac.update(&1u32.to_be_bytes());
    let mut u = mac.finalize().into_bytes().to_vec();
    let mut out = u.clone();
    for _ in 1..rounds {
        let mut mac = HmacSha256::new_from_slice(password).unwrap();
        mac.update(&u);
        u = mac.finalize().into_bytes().to_vec();
        for i in 0..out.len() {
            out[i] ^= u[i];
        }
    }
    out
}

fn hash_password(password: &str, salt_hex: &str) -> String {
    let dk = pbkdf2_sha256(password.as_bytes(), &unhex(salt_hex), 20_000);
    format!("pbkdf2$20000${salt_hex}${}", hex(&dk))
}

fn random_hex(n: usize) -> String {
    let mut buf = vec![0u8; n];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut buf);
    }
    hex(&buf)
}

fn native_path(config_path: &str) -> std::path::PathBuf {
    std::path::Path::new(config_path).parent()
        .map(|p| p.join("native.json"))
        .unwrap_or_else(|| std::path::PathBuf::from("native.json"))
}
fn load_native(config_path: &str) -> Value {
    std::fs::read_to_string(native_path(config_path)).ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}))
}
fn save_native(config_path: &str, v: &Value) {
    let _ = std::fs::write(native_path(config_path),
        serde_json::to_string_pretty(v).unwrap());
}

impl Console {
    fn load_cfg(&self) -> Value {
        std::fs::read_to_string(&self.config_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}))
    }

    fn save_cfg(&self, cfg: &Value) {
        let tmp = format!("{}.tmp", self.config_path);
        if std::fs::write(&tmp, serde_json::to_string_pretty(cfg).unwrap()).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            let _ = std::fs::rename(&tmp, &self.config_path);
        }
    }

    fn check_password(&self, password: &str) -> bool {
        let cfg = self.load_cfg();
        let stored = cfg["console"]["password_hash"].as_str().unwrap_or("");
        let parts: Vec<&str> = stored.split('$').collect();
        if parts[0] != "pbkdf2" { return false; }
        let (rounds, salt_hex, want) = if parts.len() == 4 {
            (parts[1].parse().unwrap_or(200_000), parts[2], parts[3])
        } else if parts.len() == 3 {
            (200_000, parts[1], parts[2])
        } else { return false; };
        hex(&pbkdf2_sha256(password.as_bytes(), &unhex(salt_hex), rounds)) == want
    }

    fn secret(&self) -> String {
        let mut cfg = self.load_cfg();
        if let Some(s) = cfg["console"]["secret"].as_str() {
            return s.to_string();
        }
        let s = random_hex(32);
        cfg["console"]["secret"] = json!(s);
        self.save_cfg(&cfg);
        s
    }

    fn make_token(&self) -> String {
        let exp = now() + 30 * 24 * 3600;
        let mut mac = HmacSha256::new_from_slice(self.secret().as_bytes()).unwrap();
        mac.update(exp.to_string().as_bytes());
        format!("{exp}.{}", hex(&mac.finalize().into_bytes()))
    }

    fn check_token(&self, token: &str) -> bool {
        let Some((exp, sig)) = token.split_once('.') else { return false };
        if exp.parse::<u64>().unwrap_or(0) < now() {
            return false;
        }
        let mut mac = HmacSha256::new_from_slice(self.secret().as_bytes()).unwrap();
        mac.update(exp.as_bytes());
        hex(&mac.finalize().into_bytes()) == sig
    }

    fn authed(&self, req: &tiny_http::Request) -> bool {
        req.headers()
            .iter()
            .find(|h| h.field.as_str().to_ascii_lowercase() == "cookie")
            .map(|h| h.value.as_str().to_string())
            .unwrap_or_default()
            .split(';')
            .filter_map(|c| c.trim().strip_prefix("xiaoai_session="))
            .any(|t| self.check_token(t))
    }

    fn history_page(&self, page: usize, size: usize, keyword: &str) -> Value {
        let mut entries: Vec<Value> = std::fs::read_to_string(&self.history_path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        entries.reverse();
        if !keyword.is_empty() {
            let kw = keyword.to_lowercase();
            entries.retain(|e| {
                e["user"].as_str().unwrap_or("").to_lowercase().contains(&kw)
                    || e["reply"].as_str().unwrap_or("").to_lowercase().contains(&kw)
            });
        }
        let total = entries.len();
        let pages = ((total + size - 1) / size).max(1);
        let page = page.clamp(1, pages);
        let start = (page - 1) * size;
        let items: Vec<Value> = entries.into_iter().skip(start).take(size).collect();
        json!({"items": items, "total": total, "page": page, "pages": pages, "size": size})
    }

    pub fn serve(self, port: u16) {
        let server = Arc::new(Server::http(format!("0.0.0.0:{port}")).expect("console bind"));
        eprintln!("console on :{port}");
        let this = Arc::new(self);
        for _ in 0..4 {
            let server = server.clone();
            let this = this.clone();
            std::thread::spawn(move || {
                for req in server.incoming_requests() {
                    this.handle_req(req);
                }
            });
        }
        loop { std::thread::sleep(std::time::Duration::from_secs(3600)); }
    }

    fn handle_req(&self, mut req: tiny_http::Request) {
            let url = req.url().to_string();
            let (path, query) = match url.split_once('?') {
                Some((p, q)) => (p.to_string(), q.to_string()),
                None => (url.clone(), String::new()),
            };
            if path.starts_with("/plugin-page/") {
                let mut raw: Vec<u8> = Vec::new();
                let _ = req.as_reader().take(4 * 1024 * 1024).read_to_end(&mut raw);
                let resp = self.proxy_plugin_page(&req, &path, &query, &raw);
                let _ = req.respond(resp);
                return;
            }
            let mut body = String::new();
            if *req.method() == Method::Post {
                let _ = req.as_reader().take(65536).read_to_string(&mut body);
            }
            let body_json: Value = serde_json::from_str(&body).unwrap_or_else(|_| json!({}));
            let (status, ctype, payload, extra) =
                self.handle(req.method(), &path, &query, &body_json, &req);
            let mut resp = Response::from_string(payload)
                .with_status_code(status)
                .with_header(Header::from_bytes(&b"Content-Type"[..], ctype.as_bytes()).unwrap());
            for (k, v) in extra {
                resp = resp.with_header(Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap());
            }
        let _ = req.respond(resp);
    }

    /// 服务插件页面反向代理：同端口 /plugin-page/<dir>/... -> 127.0.0.1:<port>/...
    /// HTML 注入控制台主题 CSS（通用机制，所有服务插件复用）
    fn proxy_plugin_page(
        &self,
        req: &tiny_http::Request,
        path: &str,
        query: &str,
        raw_body: &[u8],
    ) -> Response<std::io::Cursor<Vec<u8>>> {
        let err = |code: u16, msg: &str| {
            Response::from_string(msg.to_string()).with_status_code(code)
        };
        if !self.authed(req) {
            return err(401, "unauthorized");
        }
        let rest = path.trim_start_matches("/plugin-page/");
        let (dir, sub) = match rest.split_once('/') {
            Some((d, s)) => (d, format!("/{s}")),
            None => (rest, "/".to_string()),
        };
        let Some((_cmd, port, _title, keep_prefix, theme_css_on)) = crate::plugins::service_info(dir) else {
            return err(404, "no such plugin page");
        };
        let sub = if keep_prefix { path.to_string() } else { sub };
        let mut url = format!("http://127.0.0.1:{port}{sub}");
        if !query.is_empty() { url.push('?'); url.push_str(query); }
        let agent = ureq::AgentBuilder::new().redirects(0)
            .timeout(std::time::Duration::from_secs(15)).build();
        let mut r = match *req.method() {
            Method::Post => agent.post(&url),
            Method::Put => agent.put(&url),
            Method::Delete => agent.delete(&url),
            _ => agent.get(&url),
        };
        for h in req.headers() {
            let name = h.field.as_str().to_string().to_ascii_lowercase();
            if ["cookie", "content-type", "accept", "x-requested-with"]
                .contains(&name.as_str()) {
                r = r.set(&name, &h.value.to_string());
            }
        }
        let resp = if raw_body.is_empty() && *req.method() == Method::Get {
            r.call()
        } else {
            r.send_bytes(raw_body)
        };
        let mut resp = match resp {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return err(502, &format!("插件服务未响应: {e}")),
        };
        // 跳登录页 -> 自动登录后带 cookie 重试，并把 cookie 种给浏览器
        let mut extra_cookie: Option<String> = None;
        if (300..400).contains(&resp.status())
            && resp.header("location").map(|l| l.contains("login")).unwrap_or(false)
        {
            if let Some(cookie) = self.auto_login_cookie(dir, port) {
                let agent = ureq::AgentBuilder::new().redirects(0)
                    .timeout(std::time::Duration::from_secs(15)).build();
                if let Ok(r2) = agent.get(&url).set("cookie", &cookie).call() {
                    resp = r2;
                    extra_cookie = Some(cookie);
                }
            }
        }
        let status = resp.status();
        let ctype = resp.content_type().to_string();
        let mut headers: Vec<(String, String)> = Vec::new();
        for name in resp.headers_names() {
            let ln = name.to_ascii_lowercase();
            if ["set-cookie", "location", "cache-control"].contains(&ln.as_str()) {
                if let Some(v) = resp.header(&name) {
                    let v = if ln == "location" && v.starts_with('/') && !keep_prefix {
                        format!("/plugin-page/{dir}{v}")
                    } else { v.to_string() };
                    headers.push((name, v));
                }
            }
        }
        let mut buf: Vec<u8> = Vec::new();
        let _ = resp.into_reader().take(8 * 1024 * 1024).read_to_end(&mut buf);
        if ctype.contains("text/html") {
            let html = String::from_utf8_lossy(&buf).to_string();
            let cookie_theme_light = req.headers().iter().any(|h|
                h.field.as_str().to_ascii_lowercase() == "cookie"
                    && h.value.to_string().contains("xiaoai_theme=light"));
            let theme_css = if query.contains("_theme=light")
                || (!query.contains("_theme=dark") && cookie_theme_light) {
                include_str!("../web/plugin-theme-light.css")
            } else {
                include_str!("../web/plugin-theme.css")
            };
            let light = query.contains("_theme=light")
                || (!query.contains("_theme=dark") && cookie_theme_light);
            let theme = if theme_css_on {
                format!("<style>{theme_css}</style>")
            } else {
                format!("<script>document.addEventListener('DOMContentLoaded',function(){{document.body.dataset.theme='{}'}})</script>",
                    if light { "light" } else { "dark" })
            };
            let html = match html.find("</head>") {
                Some(i) => format!("{}{}{}", &html[..i], theme, &html[i..]),
                None => format!("{theme}{html}"),
            };
            buf = html.into_bytes();
        }
        if let Some(c) = extra_cookie {
            headers.push(("Set-Cookie".into(), format!("{c}; Path=/")));
        }
        let mut out = Response::from_data(buf).with_status_code(status)
            .with_header(Header::from_bytes(
                &b"Content-Type"[..], ctype.as_bytes()).unwrap());
        for (k, v) in headers {
            if let Ok(h) = Header::from_bytes(k.as_bytes(), v.as_bytes()) {
                out = out.with_header(h);
            }
        }
        out
    }

    /// 服务插件自动登录：复用控制台登录态，用户不用再登插件自己的账号。
    /// 账号存插件 config.json（auto_user/auto_pass），首次自动生成并创建管理员。
    fn auto_login_cookie(&self, dir: &str, port: u16) -> Option<String> {
        let cfg = crate::plugins::get_config(dir);
        let (user, pass) = match (cfg["auto_user"].as_str(), cfg["auto_pass"].as_str()) {
            (Some(u), Some(p)) if !u.is_empty() => (u.to_string(), p.to_string()),
            _ => {
                let u = "admin".to_string();
                let p = random_hex(16);
                let mut c = cfg.clone();
                c["auto_user"] = json!(u);
                c["auto_pass"] = json!(p);
                crate::plugins::set_config(dir, &c);
                (u, p)
            }
        };
        let agent = ureq::AgentBuilder::new().redirects(0)
            .timeout(std::time::Duration::from_secs(10)).build();
        let resp = agent.post(&format!("http://127.0.0.1:{port}/loginFunc"))
            .send_json(json!({"Username": user, "Password": pass})).ok()?;
        let cookie = resp.header("set-cookie")?.to_string();
        Some(cookie.split(';').next().unwrap_or("").to_string())
    }

    fn handle(
        &self,
        method: &Method,
        path: &str,
        query: &str,
        body: &Value,
        req: &tiny_http::Request,
    ) -> (u16, String, String, Vec<(String, String)>) {
        let json_resp = |v: Value| (200, "application/json".into(), v.to_string(), vec![]);
        // 静态文件
        match path {
            "/" | "/index.html" => {
                return (200, "text/html; charset=utf-8".into(),
                        include_str!("../web/index.html").into(), vec![])
            }
            "/style.css" => {
                return (200, "text/css".into(), include_str!("../web/style.css").into(), vec![])
            }
            "/app.js" => {
                return (200, "application/javascript".into(),
                        include_str!("../web/app.js").into(), vec![])
            }
            _ => {}
        }
        if path == "/api/auth/status" {
            let cfg = self.load_cfg();
            return json_resp(json!({
                "ok": true,
                "password_set": cfg["console"]["password_hash"].is_string(),
                "authed": self.authed(req),
            }));
        }
        if path == "/api/auth/login" && *method == Method::Post {
            let ip = req
                .remote_addr()
                .map(|a| a.ip().to_string())
                .unwrap_or_default();
            let mut fails = self.login_fails.lock().unwrap();
            fails.retain(|(_, t)| now() - t < 300);
            if fails.iter().filter(|(i, _)| *i == ip).count() >= 10 {
                return (429, "application/json".into(),
                        json!({"ok": false, "error": "尝试太多次，稍后再试"}).to_string(), vec![]);
            }
            let pw = body["password"].as_str().unwrap_or("");
            // 首次登录设密码：无哈希时把输入设为密码
            {
                let mut cfg0 = self.load_cfg();
                if cfg0["console"]["password_hash"].as_str().unwrap_or("").is_empty() && !pw.is_empty() {
                    cfg0["console"]["password_hash"] = json!(hash_password(pw, &random_hex(16)));
                    self.save_cfg(&cfg0);
                }
            }
            if self.check_password(pw) {
                // rehash: 旧 20 万轮哈希升级到 2 万轮，下次登录快
                let mut cfg2 = self.load_cfg();
                let h = cfg2["console"]["password_hash"].as_str().unwrap_or("").to_string();
                if !h.starts_with("pbkdf2$20000$") {
                    cfg2["console"]["password_hash"] = json!(hash_password(pw, &random_hex(16)));
                    self.save_cfg(&cfg2);
                }
                let token = self.make_token();
                return (200, "application/json".into(), json!({"ok": true}).to_string(),
                        vec![("Set-Cookie".into(),
                              format!("xiaoai_session={token}; HttpOnly; Path=/; Max-Age=2592000; SameSite=Lax"))]);
            }
            fails.push((ip, now()));
            std::thread::sleep(std::time::Duration::from_millis(500));
            return (401, "application/json".into(),
                    json!({"ok": false, "error": "密码不对"}).to_string(), vec![]);
        }
        if path == "/api/auth/logout" {
            return (200, "application/json".into(), json!({"ok": true}).to_string(),
                    vec![("Set-Cookie".into(),
                          "xiaoai_session=; HttpOnly; Path=/; Max-Age=0".into())]);
        }
        if path.starts_with("/api/") && !self.authed(req) {
            return (401, "application/json".into(),
                    json!({"ok": false, "error": "unauthorized"}).to_string(), vec![]);
        }
        match (method, path) {
            (Method::Get, "/api/status") => {
                let cfg = crate::config::Config::load(&self.config_path);
                let models = cfg.current_models();
                let mem = std::fs::read_to_string(&self.memory_path).unwrap_or_default();
                json_resp(json!({
                    "ok": true,
                    "uptime_s": std::fs::read_to_string("/proc/uptime").ok()
                    .and_then(|s| s.split_whitespace().next()
                        .and_then(|v| v.parse::<f64>().ok()))
                    .map(|v| v as u64).unwrap_or(now() - self.start_time),
                    "primary": models.first().map(|(p, m)| format!("{p}/{m}")),
                    "fallback": models.get(1).map(|(p, m)| format!("{p}/{m}")),
                    "memory_lines": mem.lines().filter(|l| !l.trim().is_empty()).count(),
                    "tokens": token_stats(&self.history_path),
                    "sys": sys_stats(),
                }))
            }
            (Method::Get, "/api/history") => {
                let get = |k: &str| {
                    query.split('&').find_map(|kv| {
                        kv.split_once('=').and_then(|(a, b)| {
                            if a == k { Some(urldecode(b)) } else { None }
                        })
                    })
                };
                let page = get("page").and_then(|v| v.parse().ok()).unwrap_or(1);
                let size = get("size").and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(10).clamp(1, 100);
                json_resp(self.history_page(page, size, &get("keyword").unwrap_or_default()))
            }
            (Method::Get, "/api/memory") => json_resp(json!({
                "ok": true,
                "content": std::fs::read_to_string(&self.memory_path).unwrap_or_default(),
            })),
            (Method::Post, "/api/memory") => {
                let content = body["content"].as_str().unwrap_or("");
                match std::fs::write(&self.memory_path, content) {
                    Ok(_) => json_resp(json!({"ok": true})),
                    Err(e) => json_resp(json!({"ok": false, "error": e.to_string()})),
                }
            }
            (Method::Post, "/api/memory/extract") => {
                let cfg = crate::config::Config::load(&self.config_path);
                match crate::memory_extract::extract(&cfg, &self.history_path, &self.memory_path) {
                    Ok(n) => json_resp(json!({"ok": true, "added": n})),
                    Err(e) => json_resp(json!({"ok": false, "error": e})),
                }
            }
            (Method::Get, "/api/music/status") => {
                json_resp(crate::music::status())
            }
            (Method::Post, "/api/music/control") => {
                let action = body["action"].as_str().unwrap_or("");
                let msg = match action {
                    "play" => crate::music::play_query(
                        body["query"].as_str().unwrap_or("")),
                    "seek" => { crate::music::seek(
                        body["offset"].as_u64().unwrap_or(0)); String::new() }
                    _ => { crate::music::control(action); String::new() }
                };
                json_resp(json!({"ok": true, "msg": msg}))
            }
            (Method::Get, "/api/navidrome") => {
                let cfg = self.load_cfg();
                let n = &cfg["navidrome"];
                json_resp(json!({
                    "base": n["base"].as_str().unwrap_or(""),
                    "user": n["user"].as_str().unwrap_or(""),
                    "password_set": n["password"].as_str()
                        .map(|p| !p.is_empty()).unwrap_or(false),
                }))
            }
            (Method::Post, "/api/navidrome") => {
                let mut cfg = self.load_cfg();
                let old_pass = cfg["navidrome"]["password"]
                    .as_str().unwrap_or("").to_string();
                let pass = body["password"].as_str().unwrap_or("");
                cfg["navidrome"] = json!({
                    "base": body["base"].as_str().unwrap_or("").trim(),
                    "user": body["user"].as_str().unwrap_or("").trim(),
                    "password": if pass.is_empty() { old_pass } else { pass.to_string() },
                });
                self.save_cfg(&cfg); let ok = true;
                json_resp(json!({"ok": ok}))
            }
            (Method::Get, "/api/plugins") => {
                json_resp(json!({"ok": true, "plugins": crate::plugins::list_all(), "pages": crate::plugins::page_plugins()}))
            }
            (Method::Post, "/api/plugins/toggle") => {
                let dir = body["dir"].as_str().unwrap_or("");
                let en = body["enabled"].as_bool().unwrap_or(true);
                if en {
                    let missing = crate::plugins::missing_required(dir);
                    if !missing.is_empty() {
                        return json_resp(json!({"ok": false,
                            "error": format!("请先配置：{}", missing.join("、"))}));
                    }
                }
                json_resp(json!({"ok": crate::plugins::set_enabled(dir, en)}))
            }
            (Method::Get, "/api/plugins/config") => {
                let dir = query.split("dir=").nth(1).unwrap_or("").split("&").next().unwrap_or("");
                json_resp(json!({"ok": true, "config": crate::plugins::get_config(dir)}))
            }
            (Method::Post, "/api/plugins/config") => {
                let dir = body["dir"].as_str().unwrap_or("");
                json_resp(json!({"ok": crate::plugins::set_config(dir, &body["config"])}))
            }
            (Method::Post, "/api/plugins/delete") => {
                let dir = body["dir"].as_str().unwrap_or("");
                json_resp(json!({"ok": crate::plugins::delete(dir)}))
            }
            (Method::Get, "/api/plugins/readme") => {
                let dir = query.split("dir=").nth(1).unwrap_or("").split("&").next().unwrap_or("");
                json_resp(json!({"ok": true, "readme": crate::plugins::readme(dir)}))
            }
            (Method::Get, "/api/plugins/available") => {
                match crate::plugins::available() {
                    Ok(v) => json_resp(json!({"ok": true, "plugins": v})),
                    Err(e) => json_resp(json!({"ok": false, "error": e})),
                }
            }
            (Method::Post, "/api/plugins/install") => {
                let dir = body["dir"].as_str().unwrap_or("");
                match crate::plugins::install(dir) {
                    Ok(()) => json_resp(json!({"ok": true})),
                    Err(e) => json_resp(json!({"ok": false, "error": e})),
                }
            }
            (Method::Get, "/api/exceptions") => {
                let lists = load_native(&self.config_path);
                json_resp(json!({"exceptions": lists["exceptions"].as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect::<Vec<_>>())
                    .unwrap_or_else(|| vec!["打开电脑".into(), "关闭电脑".into()])}))
            }
            (Method::Post, "/api/exceptions") => {
                let mut lists = load_native(&self.config_path);
                if let Some(a) = body["exceptions"].as_array() {
                    lists["exceptions"] = json!(a.iter()
                        .filter_map(|v| v.as_str().map(String::from)).collect::<Vec<_>>());
                    save_native(&self.config_path, &lists);
                }
                json_resp(json!({"ok": true}))
            }
            (Method::Get, "/api/enabled") => {
                let cfg = self.load_cfg();
                json_resp(json!({"enabled": cfg["enabled"].as_bool().unwrap_or(true)}))
            }
            (Method::Post, "/api/enabled") => {
                let enabled = body["enabled"].as_bool().unwrap_or(true);
                let mut cfg = self.load_cfg();
                cfg["enabled"] = json!(enabled);
                self.save_cfg(&cfg);
                std::thread::spawn(move || crate::instruction::set_hook_enabled(enabled));
                json_resp(json!({"ok": true, "enabled": enabled}))
            }
            (Method::Get, "/api/prompt") => {
                let cfg = self.load_cfg();
                json_resp(json!({
                    "prompt": cfg["system_prompt"].as_str()
                        .unwrap_or(crate::agent::SYSTEM_PROMPT),
                }))
            }
            (Method::Post, "/api/prompt") => {
                let prompt = body["prompt"].as_str().unwrap_or("").trim().to_string();
                let mut cfg = self.load_cfg();
                if prompt.is_empty() {
                    if let Some(o) = cfg.as_object_mut() { o.remove("system_prompt"); }
                } else {
                    cfg["system_prompt"] = json!(prompt);
                }
                self.save_cfg(&cfg);
                json_resp(json!({"ok": true}))
            }
            (Method::Get, "/api/config") => {
                let cfg = crate::config::Config::load(&self.config_path);
                let available: Vec<String> = cfg
                    .providers
                    .iter()
                    .flat_map(|(name, p)| {
                        p.model_ids().into_iter().map(move |m| format!("{name}/{m}"))
                    })
                    .collect();
                let models = cfg.current_models();
                json_resp(json!({
                    "ok": true,
                    "available": available,
                    "primary": models.first().map(|(p, m)| format!("{p}/{m}")),
                    "fallback": models.get(1).map(|(p, m)| format!("{p}/{m}")),
                }))
            }
            (Method::Post, "/api/config") => {
                let parse = |v: &Value| -> Option<(String, String)> {
                    v.as_str()?.split_once('/').map(|(p, m)| (p.into(), m.into()))
                };
                let mut cfg = self.load_cfg();
                let mut models = vec![];
                if let Some(m) = parse(&body["primary"]) {
                    models.push(json!([m.0, m.1]));
                }
                if let Some(m) = parse(&body["fallback"]) {
                    models.push(json!([m.0, m.1]));
                }
                cfg["models"] = json!(models);
                self.save_cfg(&cfg);
                json_resp(json!({"ok": true}))
            }
            (Method::Get, "/api/providers") => {
                let cfg = self.load_cfg();
                let mut list = vec![];
                if let Some(obj) = cfg["providers"].as_object() {
                    for (name, v) in obj {
                        let models: Vec<String> = v["models"].as_array()
                            .map(|a| a.iter().filter_map(|m| {
                                m.as_str().map(|x| x.to_string())
                                    .or_else(|| m["id"].as_str().map(|x| x.to_string()))
                            }).collect())
                            .unwrap_or_default();
                        list.push(json!({
                            "name": name,
                            "base_url": v["base_url"].as_str()
                                .or_else(|| v["baseUrl"].as_str()).unwrap_or(""),
                            "key_configured": v["api_key"].as_str()
                                .or_else(|| v["apiKey"].as_str())
                                .map(|k| !k.is_empty()).unwrap_or(false),
                            "models": models,
                        }));
                    }
                }
                list.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
                json_resp(json!({"ok": true, "providers": list}))
            }
            (Method::Post, "/api/providers") => {
                let action = body["action"].as_str().unwrap_or("");
                let name = body["name"].as_str().unwrap_or("").trim().to_string();
                if name.is_empty() {
                    return json_resp(json!({"ok": false, "error": "名称不能为空"}));
                }
                let mut cfg = self.load_cfg();
                if !cfg["providers"].is_object() {
                    cfg["providers"] = json!({});
                }
                match action {
                    "delete" => {
                        cfg["providers"].as_object_mut().unwrap().remove(&name);
                    }
                    "save" => {
                        let base_url = body["base_url"].as_str().unwrap_or("").trim();
                        let models: Vec<String> = body["models"].as_str().unwrap_or("")
                            .split(|c| c == ',' || c == '\n' || c == '，')
                            .map(|m| m.trim().to_string())
                            .filter(|m| !m.is_empty()).collect();
                        if base_url.is_empty() || models.is_empty() {
                            return json_resp(json!({"ok": false,
                                "error": "base_url 和模型不能为空"}));
                        }
                        let old_key = cfg["providers"][&name]["api_key"].as_str()
                            .unwrap_or("").to_string();
                        let key = body["api_key"].as_str().unwrap_or("").trim();
                        cfg["providers"][&name] = json!({
                            "base_url": base_url,
                            "api_key": if key.is_empty() { old_key } else { key.to_string() },
                            "models": models,
                        });
                    }
                    _ => return json_resp(json!({"ok": false, "error": "未知操作"})),
                }
                self.save_cfg(&cfg);
                json_resp(json!({"ok": true}))
            }
            (Method::Post, "/api/auth/password") => {
                let old = body["old"].as_str().unwrap_or("");
                let new = body["new"].as_str().unwrap_or("");
                if !self.check_password(old) {
                    return json_resp(json!({"ok": false, "error": "原密码不对"}));
                }
                if new.len() < 6 {
                    return json_resp(json!({"ok": false, "error": "密码至少 6 位"}));
                }
                let mut cfg = self.load_cfg();
                cfg["console"]["password_hash"] = json!(hash_password(new, &random_hex(16)));
                self.save_cfg(&cfg);
                json_resp(json!({"ok": true}))
            }
            (Method::Get, "/api/speaker/status") => {
                let uptime = std::fs::read_to_string("/proc/uptime")
                    .ok()
                    .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
                    .unwrap_or(0.0);
                let mem = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
                let mem_total = mem.lines().next().unwrap_or("").to_string();
                json_resp(json!({
                    "ok": true, "online": true,
                    "uptime_s": uptime as u64, "mem": mem_total,
                }))
            }
            _ => (404, "application/json".into(),
                  json!({"ok": false, "error": "not found"}).to_string(), vec![]),
        }
    }
}

fn urldecode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
                out.push(bytes[i]);
                i += 1;
            }
            b'+' => { out.push(b' '); i += 1; }
            b => { out.push(b); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn sha256_hex(s: &str) -> String {
    hex(&Sha256::digest(s.as_bytes()))
}

fn token_stats(path: &str) -> Value {
    let today = {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 + 8 * 3600;
        let days = now.div_euclid(86400);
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
        format!("{:04}-{:02}-{:02}", y, m + 1, rem + 1)
    };
    let (mut tp, mut tc, mut ap, mut ac) = (0u64, 0u64, 0u64, 0u64);
    let mut daily_map: std::collections::BTreeMap<String, u64> = Default::default();
    if let Ok(content) = std::fs::read_to_string(path) {
        for line in content.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            let pt = v["prompt_tokens"].as_u64().unwrap_or(0);
            let ct = v["completion_tokens"].as_u64().unwrap_or(0);
            ap += pt; ac += ct;
            if let Some(t) = v["time"].as_str() {
                if t.starts_with(&today) { tp += pt; tc += ct; }
                if t.len() >= 10 {
                    *daily_map.entry(t[..10].to_string()).or_default() += pt + ct;
                }
            }
        }
    }
    // 日图表优先读独立日统计文件，没有则用历史汇总兜底
    let daily: Vec<Value> = std::fs::read_to_string(format!("{path}.daily"))
        .ok()
        .and_then(|c| serde_json::from_str::<Value>(&c).ok())
        .and_then(|v| v.as_object().cloned())
        .map(|obj| {
            let mut items: Vec<(String, u64)> = obj.into_iter()
                .map(|(d, t)| (d, t.as_u64().unwrap_or(0))).collect();
            items.sort();
            items.into_iter().rev().take(30).collect::<Vec<_>>()
                .into_iter().rev()
                .map(|(d, t)| json!({"date": d, "tokens": t})).collect()
        })
        .unwrap_or_else(|| daily_map.into_iter().rev().take(30).collect::<Vec<_>>()
            .into_iter().rev()
            .map(|(d, t)| json!({"date": d, "tokens": t})).collect());
    // 累计优先读独立计数器，没有则用历史汇总兜底
    let (ap, ac) = std::fs::read_to_string(format!("{path}.tokens"))
        .ok()
        .and_then(|c| serde_json::from_str::<Value>(&c).ok())
        .map(|v| (v["prompt"].as_u64().unwrap_or(ap), v["completion"].as_u64().unwrap_or(ac)))
        .unwrap_or((ap, ac));
    json!({"today_prompt": tp, "today_completion": tc,
           "total_prompt": ap, "total_completion": ac,
           "daily": daily})
}

fn sys_stats() -> Value {
    use std::sync::Mutex;
    static LAST: Mutex<Option<(u64, u64)>> = Mutex::new(None);
    let cpu_pct = (|| -> Option<f64> {
        let stat = std::fs::read_to_string("/proc/stat").ok()?;
        let line = stat.lines().next()?;
        let nums: Vec<u64> = line.split_whitespace().skip(1)
            .filter_map(|x| x.parse().ok()).collect();
        if nums.len() < 4 { return None; }
        let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
        let total: u64 = nums.iter().sum();
        let mut last = LAST.lock().ok()?;
        let pct = match *last {
            Some((lt, li)) if total > lt => {
                let dt = (total - lt) as f64;
                let di = (idle - li) as f64;
                Some(((dt - di) / dt * 100.0).clamp(0.0, 100.0))
            }
            _ => None,
        };
        *last = Some((total, idle));
        pct
    })().unwrap_or(0.0);
    let (mut mem_total, mut mem_avail) = (0u64, 0u64);
    if let Ok(info) = std::fs::read_to_string("/proc/meminfo") {
        for line in info.lines() {
            if let Some(v) = line.strip_prefix("MemTotal:") {
                mem_total = v.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
            }
            if let Some(v) = line.strip_prefix("MemAvailable:") {
                mem_avail = v.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0);
            }
        }
    }
    let mem_pct = if mem_total > 0 {
        (mem_total - mem_avail) as f64 / mem_total as f64 * 100.0
    } else { 0.0 };
    let temp_c = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp")
        .ok().and_then(|t| t.trim().parse::<f64>().ok()).map(|v| v / 1000.0);
    json!({"temp_c": temp_c,
           "cpu_pct": (cpu_pct * 10.0).round() / 10.0,
           "mem_pct": (mem_pct * 10.0).round() / 10.0,
           "mem_used_mb": (mem_total - mem_avail) / 1024,
           "mem_total_mb": mem_total / 1024})
}
