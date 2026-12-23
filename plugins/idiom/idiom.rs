use std::collections::HashSet;
use std::io::Write;

fn rand(n: usize) -> usize {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    let mut x = (t.as_nanos() as u64) ^ ((std::process::id() as u64) << 32);
    x ^= x << 13; x ^= x >> 7; x ^= x << 17;
    (x % (n.max(1) as u64)) as usize
}

fn main() {
    let text = std::env::var("PLUGIN_TEXT").unwrap_or_default();
    let lex: Vec<String> = std::fs::read_to_string("idioms.txt").unwrap_or_default()
        .lines().map(|s| s.trim().to_string()).filter(|s| s.chars().count() == 4).collect();
    let set: HashSet<&str> = lex.iter().map(|s| s.as_str()).collect();
    let mut head_count: std::collections::HashMap<char, usize> = std::collections::HashMap::new();
    let mut freq: std::collections::HashMap<char, usize> = std::collections::HashMap::new();
    for w in &lex {
        *head_count.entry(w.chars().next().unwrap()).or_default() += 1;
        for c in w.chars() { *freq.entry(c).or_default() += 1; }
    }
    let cont = |c: char| head_count.get(&c).copied().unwrap_or(0);
    let used: Vec<String> = std::fs::read_to_string(".used").unwrap_or_default()
        .lines().map(|s| s.to_string()).collect();
    let last = std::fs::read_to_string(".last").unwrap_or_default().trim().to_string();

    let pick = |head: Option<char>, used: &[String]| -> Option<String> {
        let cands: Vec<&String> = lex.iter().filter(|w| {
            head.map_or(true, |h| w.starts_with(h))
                && !used.contains(w)
                && cont(w.chars().last().unwrap()) >= 5
        }).collect();
        if cands.is_empty() { return None; }
        let mut cands = cands;
        cands.sort_by_key(|w| std::cmp::Reverse(w.chars().map(|c| freq.get(&c).copied().unwrap_or(0)).sum::<usize>()));
        let top = cands.len().min(50);
        Some(cands[rand(top)].clone())
    };
    let save = |idiom: &str, used: &[String]| {
        let _ = std::fs::write(".last", idiom);
        let mut u = used.to_vec();
        if !u.contains(&idiom.to_string()) { u.push(idiom.to_string()); }
        let _ = std::fs::write(".used", u.join("\n"));
    };

    // 开局
    if last.is_empty() || text.contains("成语接龙") {
        let _ = std::fs::write(".used", "");
        if let Some(w) = pick(None, &[]) {
            save(&w, &[]);
            println!("{w}。轮到你接「{}」字开头的成语。", w.chars().last().unwrap());
        }
        return;
    }
    // 取用户说的四字成语（取前四个汉字）
    let han: String = text.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).collect();
    let user: String = han.chars().take(4).collect();
    let need = last.chars().last().unwrap_or(' ');
    if user.chars().count() < 4 || !set.contains(user.as_str()) {
        println!("「{text}」不是成语。请接「{need}」字开头的成语。");
        return;
    }
    if !user.starts_with(need) {
        println!("「{user}」首字不对，要接「{need}」字开头。请重新接。");
        return;
    }
    let mut used2 = used.clone();
    if !used2.contains(&user) { used2.push(user.clone()); }
    match pick(user.chars().last(), &used2) {
        Some(w) => {
            save(&w, &used2);
            println!("{w}。轮到你接「{}」字开头的成语。", w.chars().last().unwrap());
        }
        None => {
            let _ = std::fs::write(".last", "");
            println!("我接不上了，你赢了！游戏结束。");
        }
    }
    let _ = std::io::stdout().flush();
}
