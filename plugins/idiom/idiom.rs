use std::collections::HashMap;

fn rand(n: usize) -> usize {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    let mut x = (t.as_nanos() as u64) ^ ((std::process::id() as u64) << 32);
    x ^= x << 13; x ^= x >> 7; x ^= x << 17;
    (x % (n.max(1) as u64)) as usize
}

struct Lex { word: String, py: Vec<String> }

fn load() -> Vec<Lex> {
    std::fs::read_to_string("idioms.txt").unwrap_or_default().lines().filter_map(|l| {
        let mut it = l.split_whitespace();
        let w = it.next()?.to_string();
        let py: Vec<String> = it.map(|s| s.to_string()).collect();
        if w.chars().count() == 4 && py.len() == 4 { Some(Lex { word: w, py }) } else { None }
    }).collect()
}

fn read_state() -> (String, u32, u32, Vec<String>) {
    let s = std::fs::read_to_string(".state").unwrap_or_default();
    let mut lines = s.lines();
    let last = lines.next().unwrap_or("").to_string();
    let score: u32 = lines.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let skips: u32 = lines.next().and_then(|v| v.parse().ok()).unwrap_or(3);
    let used: Vec<String> = lines.map(|v| v.to_string()).collect();
    (last, score, skips, used)
}
fn save_state(last: &str, score: u32, skips: u32, used: &[String]) {
    let _ = std::fs::write(".state", format!("{last}\n{score}\n{skips}\n{}", used.join("\n")));
    let best: u32 = std::fs::read_to_string(".best").unwrap_or_default().trim().parse().unwrap_or(0);
    if score > best { let _ = std::fs::write(".best", score.to_string()); }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map(|s| s.as_str()).unwrap_or("");
    let (last, score, skips, used) = read_state();
    if mode == "best" {
        let best: u32 = std::fs::read_to_string(".best").unwrap_or_default().trim().parse().unwrap_or(0);
        println!("成语接龙最高分是{best}分。");
        return;
    }
    if mode == "end" {
        let best: u32 = std::fs::read_to_string(".best").unwrap_or_default().trim().parse().unwrap_or(0);
        println!("本局得分{score}分，最高分{}分。", best.max(score));
        save_state("", 0, 3, &[]);
        return;
    }
    let text = std::env::var("PLUGIN_TEXT").unwrap_or_default();
    let lex = load();
    let by_word: HashMap<&str, &Lex> = lex.iter().map(|l| (l.word.as_str(), l)).collect();
    let mut head_py_count: HashMap<&str, usize> = HashMap::new();
    let mut freq: HashMap<char, usize> = HashMap::new();
    for l in &lex {
        *head_py_count.entry(l.py[0].as_str()).or_default() += 1;
        for c in l.word.chars() { *freq.entry(c).or_default() += 1; }
    }
    let pick = |head_py: Option<&str>, used: &[String]| -> Option<&Lex> {
        let mut cands: Vec<&Lex> = lex.iter().filter(|l| {
            head_py.map_or(true, |h| l.py[0] == h)
                && !used.contains(&l.word)
                && head_py_count.get(l.py[3].as_str()).copied().unwrap_or(0) >= 5
        }).collect();
        if cands.is_empty() { return None; }
        cands.sort_by_key(|l| std::cmp::Reverse(l.word.chars().map(|c| freq.get(&c).copied().unwrap_or(0)).sum::<usize>()));
        let top = cands.len().min(50);
        Some(cands[rand(top)])
    };
    let ask = |l: &Lex| format!("{}。轮到你接「{}」字或同音字开头的成语。", l.word, l.word.chars().last().unwrap());

    if last.is_empty() || text.contains("成语接龙") {
        if let Some(w) = pick(None, &[]) {
            save_state(&w.word, 0, 3, &[w.word.clone()]);
            println!("{}", ask(w));
        }
        return;
    }
    if text.contains("最高分") {
        let best: u32 = std::fs::read_to_string(".best").unwrap_or_default().trim().parse().unwrap_or(0);
        println!("最高分{}分，本局已得{score}分。继续接「{}」字。", best.max(score), last.chars().last().unwrap_or(' '));
        return;
    }
    if text.contains("跳过") {
        if skips == 0 {
            println!("跳过机会用完了。请接「{}」字或同音字开头的成语。", last.chars().last().unwrap_or(' '));
            return;
        }
        let need_py = by_word.get(last.as_str()).map(|l| l.py[3].clone()).unwrap_or_default();
        match pick(Some(&need_py), &used) {
            Some(w) => {
                let mut u = used.clone(); u.push(w.word.clone());
                save_state(&w.word, score, skips - 1, &u);
                println!("跳过成功，还剩{}次。{}", skips - 1, ask(w));
            }
            None => println!("没得换了，请接「{}」字。", last.chars().last().unwrap_or(' ')),
        }
        return;
    }
    let han: String = text.chars().filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c)).collect();
    let user: String = han.chars().take(4).collect();
    let need_char = last.chars().last().unwrap_or(' ');
    let need_py = by_word.get(last.as_str()).map(|l| l.py[3].clone()).unwrap_or_default();
    let Some(ul) = by_word.get(user.as_str()) else {
        println!("「{text}」不是成语。请接「{need_char}」字或同音字开头的成语，也可以说跳过。");
        return;
    };
    if ul.py[0] != need_py {
        println!("「{user}」读音不对，要接「{need_char}」字或同音字开头。请重新接，也可以说跳过。");
        return;
    }
    let mut u = used.clone();
    if !u.contains(&user) { u.push(user.clone()); }
    match pick(Some(&ul.py[3]), &u) {
        Some(w) => {
            u.push(w.word.clone());
            save_state(&w.word, score + 1, skips, &u);
            println!("接对了，得{}分。{}", score + 1, ask(w));
        }
        None => {
            save_state("", score + 1, skips, &u);
            println!("我接不上了，你赢了！本局得分{}分。", score + 1);
        }
    }
}
