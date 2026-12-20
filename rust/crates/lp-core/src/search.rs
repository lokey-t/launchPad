use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock};

use pinyin::ToPinyin;
use unicode_normalization::UnicodeNormalization;

use crate::config::{AppEntry, AppItem, LauncherConfig};

const MAX_CACHE_ENTRIES: usize = 16_384;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryToken {
    pub raw: String,
    pub compact: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedQuery {
    pub needle: String,
    pub tokens: Vec<QueryToken>,
}

struct CachedName {
    compact: String,
    chars: Vec<char>,
    pinyin_full: Option<String>,
    pinyin_initials: Option<String>,
}

static NAME_CACHE: OnceLock<RwLock<HashMap<String, Arc<CachedName>>>> = OnceLock::new();

fn name_cache() -> &'static RwLock<HashMap<String, Arc<CachedName>>> {
    NAME_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn compact(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.nfkc() {
        if ch.is_alphanumeric() {
            for upper in ch.to_uppercase() {
                out.push(upper);
            }
        }
    }
    out
}

fn build_cached_name(name: &str) -> CachedName {
    let compact_str = compact(name);
    let chars: Vec<char> = compact_str.chars().collect();

    let has_pinyin = name.nfkc().any(|ch| ch.to_pinyin().is_some());
    let (pinyin_full, pinyin_initials) = if has_pinyin {
        let mut full = String::with_capacity(name.len() * 3);
        let mut initials = String::with_capacity(name.len());
        for ch in name.nfkc() {
            if let Some(py) = ch.to_pinyin() {
                let plain = py.plain();
                for b in plain.bytes() {
                    full.push(b.to_ascii_uppercase() as char);
                }
                if let Some(first) = plain.chars().next() {
                    initials.push(first.to_ascii_uppercase());
                }
            } else if ch.is_alphanumeric() {
                for upper in ch.to_uppercase() {
                    full.push(upper);
                    initials.push(upper);
                }
            }
        }
        (Some(full), Some(initials))
    } else {
        (None, None)
    };

    CachedName {
        compact: compact_str,
        chars,
        pinyin_full,
        pinyin_initials,
    }
}

fn get_cached_name(name: &str) -> Arc<CachedName> {
    let cache = name_cache();
    if let Ok(guard) = cache.read()
        && let Some(hit) = guard.get(name)
    {
        return Arc::clone(hit);
    }

    let built = Arc::new(build_cached_name(name));
    if let Ok(mut guard) = cache.write() {
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.clear();
        }
        guard
            .entry(name.to_string())
            .or_insert_with(|| Arc::clone(&built));
    }
    built
}

pub fn prepare(query: &str) -> PreparedQuery {
    let needle = compact(query);
    let tokens = query
        .split(' ')
        .filter(|t| !t.is_empty())
        .map(|t| QueryToken {
            raw: t.to_string(),
            compact: compact(t),
        })
        .collect();
    PreparedQuery { needle, tokens }
}

pub fn score(name: &str, path: &str, query: &str) -> Option<u8> {
    score_prepared(name, path, &prepare(query))
}

pub fn score_prepared(name: &str, path: &str, query: &PreparedQuery) -> Option<u8> {
    let needle = &query.needle;
    if needle.is_empty() {
        return None;
    }

    let cached = get_cached_name(name);
    let text = &cached.compact;

    if text == needle {
        return Some(0);
    }
    if text.starts_with(needle.as_str()) {
        return Some(1);
    }
    if text.contains(needle.as_str()) {
        return Some(2);
    }

    let mut best = 0u8;
    for token in &query.tokens {
        let part = &token.compact;
        if part.is_empty() {
            continue;
        }
        if text.contains(part.as_str()) {
            best = best.max(2);
            continue;
        }
        if is_subsequence(text, part) || pinyin_matches(&cached, part) {
            best = best.max(3);
            continue;
        }
        if cached.chars.len() <= 128 {
            let part_chars: Vec<char> = part.chars().collect();
            if part_chars.len() >= 4 && one_edit(&cached.chars, &part_chars) {
                best = best.max(4);
                continue;
            }
        }
        if contains_ignore_case(path, &token.raw) {
            best = best.max(5);
            continue;
        }
        return None;
    }

    Some(best)
}

fn pinyin_matches(cached: &CachedName, part: &str) -> bool {
    let (Some(full), Some(initials)) = (&cached.pinyin_full, &cached.pinyin_initials) else {
        return false;
    };
    full.contains(part)
        || initials.contains(part)
        || is_subsequence(initials, part)
        || is_subsequence(full, part)
}

fn is_subsequence(haystack: &str, needle: &str) -> bool {
    let mut needle_chars = needle.chars();
    let Some(mut target) = needle_chars.next() else {
        return true;
    };
    for ch in haystack.chars() {
        if ch == target {
            match needle_chars.next() {
                Some(next) => target = next,
                None => return true,
            }
        }
    }
    false
}

pub fn one_edit(a: &[char], b: &[char]) -> bool {
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (mut i, mut j, mut errors) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        errors += 1;
        if errors > 1 {
            return false;
        }
        if a.len() >= b.len() {
            i += 1;
        }
        if b.len() >= a.len() {
            j += 1;
        }
    }
    errors + (a.len() - i) + (b.len() - j) <= 1
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle.is_ascii() {
        let hay = haystack.as_bytes();
        let pat = needle.as_bytes();
        return hay
            .windows(pat.len())
            .any(|window| window.eq_ignore_ascii_case(pat));
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// Searches all added apps across categories and folders, ordered by `(score, original_order)`.
pub fn search_apps(config: &LauncherConfig, query: &str, limit: usize) -> Vec<AppItem> {
    let trimmed = query.trim();
    if trimmed.is_empty() || limit == 0 {
        return Vec::new();
    }
    let prepared = prepare(trimmed);
    if prepared.needle.is_empty() {
        return Vec::new();
    }

    let mut seen = HashSet::<String>::new();
    let mut matches = Vec::<(u8, usize, AppItem)>::new();
    let mut seq = 0usize;

    let mut consider = |item: &AppItem| {
        if !seen.insert(item.id.clone()) {
            return;
        }
        let path = item.path.as_deref().unwrap_or("");
        if let Some(s) = score_prepared(&item.name, path, &prepared) {
            matches.push((s, seq, item.clone()));
        }
        seq += 1;
    };

    for category in &config.categories {
        for entry in category.visible_entries() {
            match entry {
                AppEntry::App(item) => consider(item),
                AppEntry::Folder(folder) => {
                    for child in &folder.items {
                        consider(child);
                    }
                }
                AppEntry::Unknown(_) => {}
            }
        }
    }

    matches.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    matches.truncate(limit);
    matches.into_iter().map(|(_, _, item)| item).collect()
}
