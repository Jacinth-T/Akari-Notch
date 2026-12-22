//! Exact port of `scoreApp` & `rankAppMatches` from `src/features/apps/store.ts`.

pub fn score_app(name: &str, query: &str) -> i32 {
    let n = name.trim().to_lowercase();
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return 0;
    }
    if n == q {
        return 1000;
    }
    if n.starts_with(&q) {
        return 800;
    }
    let words: Vec<&str> = n
        .split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '/' | '.'))
        .filter(|w| !w.is_empty())
        .collect();
    for w in &words {
        if w.starts_with(&q) {
            return 600;
        }
    }
    if let Some(byte_idx) = n.find(&q) {
        let char_idx = n[..byte_idx].chars().count() as i32;
        return 400 - char_idx.min(50);
    }
    if words.len() > 1 {
        let acronym: String = words.iter().filter_map(|w| w.chars().next()).collect();
        if acronym.starts_with(&q) {
            return 300;
        }
    }

    let n_chars: Vec<char> = n.chars().collect();
    let q_chars: Vec<char> = q.chars().collect();
    let mut qi = 0usize;
    let mut consecutive = 0i32;
    let mut max_consecutive = 0i32;
    let mut first_idx = -1i32;
    let mut last_idx = -1i32;
    for (i, &nc) in n_chars.iter().enumerate() {
        if qi >= q_chars.len() {
            break;
        }
        if nc == q_chars[qi] {
            if first_idx == -1 {
                first_idx = i as i32;
            }
            last_idx = i as i32;
            qi += 1;
            consecutive += 1;
            max_consecutive = max_consecutive.max(consecutive);
        } else {
            consecutive = 0;
        }
    }
    if qi == q_chars.len() {
        let span = last_idx - first_idx + 1;
        return (100 + max_consecutive * 15 - span).max(50);
    }
    0
}

pub fn normalize_app_path(p: &str) -> String {
    let s = p.trim();
    let s = s.strip_prefix(r"\\?\").unwrap_or(s);
    s.replace('/', "\\").to_lowercase()
}
