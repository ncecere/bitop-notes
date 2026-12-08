use std::collections::HashMap;
use std::sync::LazyLock;

use bitop_core::Note;
use comrak::{Options, markdown_to_html};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;

static WIKILINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[([^\[\]\r\n]+)\]\]").expect("valid wikilink regex"));

/// Encode a vault path or query value safely for URL query parameters.
pub fn encode_query_value(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// Render a note's Markdown body into safe HTML (GFM tables, task lists, strikethrough)
/// with Obsidian `[[wikilinks]]` rewritten to navigable `/note?path=...` links.
pub fn render_note_html(note: &Note) -> String {
    let mut resolved_targets: HashMap<String, String> = HashMap::new();
    for link in &note.outgoing_links {
        if let Some(ref resolved) = link.target_path {
            resolved_targets.insert(link.target_raw.to_ascii_lowercase(), resolved.clone());
        }
    }

    // Rewrite `[[target#heading|alias]]` outside fenced code blocks into standard Markdown links
    // before passing to Comrak so Comrak preserves safe HTML escaping and formatting.
    let preprocessed = rewrite_wikilinks_for_html(&note.body, &resolved_targets);

    let mut options = Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    options.extension.footnotes = true;
    // Keep `render.unsafe_` false (default) so arbitrary raw HTML/scripts cannot execute.

    markdown_to_html(&preprocessed, &options)
}

fn rewrite_wikilinks_for_html(body: &str, resolved: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(body.len() + 128);
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut fence_len = 0usize;

    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some((ch, len)) = detect_fence(trimmed) {
            if !in_fence {
                in_fence = true;
                fence_char = ch;
                fence_len = len;
                out.push_str(line);
                continue;
            } else if ch == fence_char && len >= fence_len && trimmed.trim_end().len() == len {
                in_fence = false;
                out.push_str(line);
                continue;
            }
        }
        if in_fence {
            out.push_str(line);
            continue;
        }

        let replaced = WIKILINK_RE.replace_all(line, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let (target_and_heading, alias) = match inner.split_once('|') {
                Some((th, a)) => (th.trim(), Some(a.trim())),
                None => (inner.trim(), None),
            };
            let (target, _heading) = match target_and_heading.split_once('#') {
                Some((t, h)) => (t.trim(), Some(h.trim())),
                None => (target_and_heading, None),
            };
            if target.is_empty() {
                return caps.get(0).map(|m| m.as_str()).unwrap_or("").to_string();
            }

            let display = alias.unwrap_or(target);
            if let Some(target_path) = resolved.get(&target.to_ascii_lowercase()) {
                let encoded = encode_query_value(target_path);
                format!("[{display}](/note?path={encoded})")
            } else {
                let encoded = encode_query_value(target);
                format!("[{display} ↗](/new?path={encoded})")
            }
        });
        out.push_str(&replaced);
    }

    out
}

fn detect_fence(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count >= 3 {
        Some((first, count))
    } else {
        None
    }
}
