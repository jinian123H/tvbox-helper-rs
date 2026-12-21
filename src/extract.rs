use std::sync::LazyLock;

use pinyin::ToPinyin;
use regex::Regex;

static JAR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(['"]?\s*spider\s*['"]?\s*:\s*['"]\s*(img\+)?)(https?://|\./)([^'"\s]+/)?([^'"\s;?}]+)"#,
    )
    .unwrap()
});
static JAR_SCOPE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(['"]?\s*spider\s*['"]?\s*:\s*['"]\s*(img\+)?)(https?://|\./)[^'"\s;?}]+"#)
        .unwrap()
});
static LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:https?://|\./)(?:[^'"\s]+/)?[^'"\s/]+\.(?:json|js|py|jar|txt|m3u)(?:\?[^'"\s]+)?"#,
    )
    .unwrap()
});
static DRPY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(import[^"']*["'])([^"']*/)?([^"']*?\.(js|jsx|ts|tsx))"#).unwrap()
});
static WALLPAPER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(['"]wallpaper['"]\s*:\s*)(['"][^'"]*['"])"#).unwrap());
static JSONERR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"['"]\s*(\w+)\s*['"]\s*:\s*([\w\u4e00-\u9fa5-]+)\s*['"]"#).unwrap()
});
static TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(['"]\s*api\s*['"]\s*:\s*['"]\s*(csp_Paper|csp_YiSo|csp_PanSou|csp_UpYun|csp_Push|csp_Zhaozy|csp_Dovx|csp_WoGG|csp_PanSearch|csp_TuGou|csp_Upyunso|csp_AliPS|csp_Yiso|csp_PushAgent|csp_Gitcafe)\s*['"].+['"]\s*ext\s*['"]\s*:\s*)(['"][^'"]*['"])"#,
    )
    .unwrap()
});
static NAME_NOISE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"[^A-Za-z0-9_\u4e00-\u9fa5-]|应用|家庭版|线路|专线|有跑马灯"#).unwrap()
});

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extracted {
    pub jar_url: Option<String>,
    pub links: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
struct LinkMatch {
    start: usize,
    end: usize,
    filename_start: usize,
    filename_end: usize,
}

#[derive(Debug, Clone, Default)]
struct LinkItem {
    resolved: String,
    raw: String,
    filename: String,
}

/// Reusable result of one URL scan: extraction and later replacement share it,
/// so `update_files` does not scan the same configuration twice.
#[derive(Debug, Clone, Default)]
pub struct LinkPlan {
    items: Vec<LinkItem>,
}

impl LinkPlan {
    pub fn urls(&self) -> Vec<String> {
        self.items.iter().map(|i| i.resolved.clone()).collect()
    }

    pub fn replace(&self, content: &str, failed: &[String]) -> String {
        let mut out = String::with_capacity(content.len());
        let mut cursor = 0;
        for item in &self.items {
            let Some(offset) = content[cursor..].find(&item.raw) else {
                continue;
            };
            let start = cursor + offset;
            let end = start + item.raw.len();
            out.push_str(&content[cursor..start]);
            if failed.iter().any(|u| u == &item.raw) {
                out.push_str(&item.raw);
            } else {
                out.push_str("./lib/");
                out.push_str(&percent_decode(&item.filename));
            }
            cursor = end;
        }
        out.push_str(&content[cursor..]);
        out
    }
}

pub fn plan_links(content: &str, base_url: &str) -> LinkPlan {
    let items = link_matches(content)
        .into_iter()
        .map(|m| LinkItem {
            resolved: join_url(base_url, &content[m.start..m.end]),
            raw: content[m.start..m.end].to_owned(),
            filename: content[m.filename_start..m.filename_end].to_owned(),
        })
        .collect();
    LinkPlan { items }
}

fn join_url(base: &str, candidate: &str) -> String {
    if let Some(rest) = candidate.strip_prefix("./") {
        let dir = match base.rfind('/') {
            Some(i) => &base[..=i],
            None => "",
        };
        format!("{dir}{rest}")
    } else {
        candidate.to_owned()
    }
}

/// Enforces the look-around conditions of the original `linkRegex` without a
/// backtracking engine: quote before the URL, quote/semicolon after it, and
/// exclusion of `spider` values and `tok*` file names.
fn link_matches(content: &str) -> Vec<LinkMatch> {
    let bytes = content.as_bytes();
    let spider_spans: Vec<(usize, usize)> = JAR_SCOPE_RE
        .find_iter(content)
        .map(|m| (m.start(), m.end()))
        .collect();
    let mut out = Vec::new();
    for whole in LINK_RE.find_iter(content) {
        let matched = whole.as_str();
        let rel_slash = matched.rfind('/').unwrap_or(0);
        let filename_start = whole.start() + rel_slash + 1;
        let query_at = matched.find('?').unwrap_or(matched.len());
        let filename_end = whole.start() + query_at;
        if content[filename_start..filename_end].starts_with("tok") {
            continue;
        }

        let mut p = whole.start();
        while p > 0 && bytes[p - 1].is_ascii_whitespace() {
            p -= 1;
        }
        let quote_before = p > 0 && (bytes[p - 1] == b'\'' || bytes[p - 1] == b'"');
        if !quote_before {
            continue;
        }
        if spider_spans
            .iter()
            .any(|(s, e)| whole.start() >= *s && whole.start() < *e)
        {
            continue;
        }

        let mut q = whole.end();
        while q < bytes.len() && bytes[q].is_ascii_whitespace() {
            q += 1;
        }
        let quote_after = q < bytes.len()
            && (bytes[q] == b'\'' || bytes[q] == b'"' || bytes[q] == b';');
        if !quote_after {
            continue;
        }

        out.push(LinkMatch {
            start: whole.start(),
            end: whole.end(),
            filename_start,
            filename_end,
        });
    }
    out
}

pub fn extract_jar_url(content: &str, base_url: &str) -> Option<String> {
    JAR_RE.captures(content).map(|c| {
        let scheme = c.get(3).map(|m| m.as_str()).unwrap_or("");
        let middle = c.get(4).map(|m| m.as_str()).unwrap_or("");
        let tail = c.get(5).map(|m| m.as_str()).unwrap_or("");
        join_url(base_url, &format!("{scheme}{middle}{tail}"))
    })
}

pub fn extract_urls(content: &str, base_url: &str) -> Extracted {
    let jar_url = extract_jar_url(content, base_url);

    let mut links = Vec::new();
    for resolved in plan_links(content, base_url).urls() {
        if !links.contains(&resolved) {
            links.push(resolved);
        }
    }
    Extracted { jar_url, links }
}

pub fn replace_jar(content: &str, jar_name: &str) -> String {
    JAR_RE
        .replace_all(content, format!("$1./{jar_name}"))
        .to_string()
}

pub fn replace_links(content: &str, failed: &[String], base_url: &str) -> String {
    plan_links(content, base_url).replace(content, failed)
}

pub fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn url_basename(url: &str) -> String {
    let without_query = url.split('?').next().unwrap_or(url);
    let name = without_query.rsplit('/').next().unwrap_or(without_query);
    percent_decode(name)
}

pub fn url_dirname(url: &str) -> String {
    let without_query = url.split('?').next().unwrap_or(url);
    match without_query.rfind('/') {
        Some(i) => without_query[..i].to_owned(),
        None => String::new(),
    }
}

pub fn apply_wallpaper(content: &str, wallpaper: &str) -> String {
    if wallpaper.is_empty() {
        return content.to_owned();
    }
    WALLPAPER_RE
        .replace_all(content, format!("$1\"{wallpaper}\""))
        .to_string()
}

pub fn fix_json_errors(content: &str) -> String {
    JSONERR_RE
        .replace_all(content, "\"$1\":\"$2\"")
        .to_string()
}

pub fn force_token_ext(content: &str, tok_ext: &str) -> String {
    TOKEN_RE
        .replace_all(content, format!("$1\"{tok_ext}\""))
        .to_string()
}

pub fn rewrite_drpy_imports(content: &str) -> (String, Vec<String>, Vec<String>) {
    let mut names = Vec::new();
    let mut dirs = Vec::new();
    let rewritten = DRPY_RE
        .replace_all(content, |caps: &regex::Captures| {
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let dir = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let name = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            if dir.is_empty() {
                return caps.get(0).map(|m| m.as_str().to_owned()).unwrap_or_default();
            }
            dirs.push(dir.to_owned());
            names.push(percent_decode(name));
            format!("{prefix}{}", percent_decode(name))
        })
        .to_string();
    (rewritten, names, dirs)
}

fn remove_name_noise(text: &str) -> String {
    NAME_NOISE_RE.replace_all(text, "").to_string()
}

pub fn pinyin_name(name: &str) -> String {
    let cleaned = remove_name_noise(name);
    let mut out = String::new();
    for ch in cleaned.chars() {
        if ('\u{4e00}'..='\u{9fa5}').contains(&ch) {
            if let Some(p) = ch.to_pinyin() {
                out.push_str(p.plain());
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn strip_comments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                i += 1;
                out.push(chars[i]);
            } else if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '\'' | '"' | '`' => {
                quote = Some(c);
                out.push(c);
                i += 1;
            }
            '/' if i + 1 < chars.len() && chars[i + 1] == '/' => {
                i += 2;
                while i < chars.len() && chars[i] != '\n' && chars[i] != '\r' {
                    i += 1;
                }
            }
            '/' if i + 1 < chars.len() && chars[i + 1] == '*' => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
                out.push(' ');
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      spider: 'img+https://cdn.test/path/fty.jar',
      sites: [
        {api: 'https://cdn.test/api.json', ext: 'http://127.0.0.1:9978/x'},
        {api: './sub/list.m3u'},
        {api: 'https://cdn.test/tok.json'}
      ]
    }"#;

    #[test]
    fn extracts_jar_and_links() {
        let got = extract_urls(SAMPLE, "https://cdn.test/root/config.js");
        assert_eq!(got.jar_url.as_deref(), Some("https://cdn.test/path/fty.jar"));
        assert_eq!(
            got.links,
            vec![
                "https://cdn.test/api.json".to_owned(),
                "https://cdn.test/root/sub/list.m3u".to_owned(),
            ]
        );
    }

    #[test]
    fn jar_replacement_preserves_prefix_and_suffix() {
        let src = r#"{"spider": "img+http://cdn.test/a/fty.jar;md5;abc"}"#;
        assert_eq!(
            replace_jar(src, "fty.jar"),
            r#"{"spider": "img+./fty.jar;md5;abc"}"#
        );
    }

    #[test]
    fn strips_comments_but_not_string_literals() {
        let src = "let a='http://x'; /* block */ let b=2; // tail\nlet c=3;";
        assert_eq!(strip_comments(src), "let a='http://x';   let b=2; \nlet c=3;");
    }

    #[test]
    fn pinyin_removes_noise() {
        assert_eq!(pinyin_name("饭太硬🚀线路"), "fantaiying");
        assert_eq!(pinyin_name("My-Config"), "My-Config");
    }

    #[test]
    fn rewrites_drpy_imports() {
        let src = "import x from './sub/douban.js'; import y from \"https://a/b/z.ts\";";
        let (text, names, dirs) = rewrite_drpy_imports(src);
        assert_eq!(names, vec!["douban.js", "z.ts"]);
        assert_eq!(dirs, vec!["./sub/", "https://a/b/"]);
        assert!(text.contains("import x from 'douban.js"));
    }
}
