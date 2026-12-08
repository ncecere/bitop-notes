use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::error::{VaultError, VaultResult};
use crate::model::{Heading, NoteLink, SectionEditMode};

static WIKILINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[\[([^\[\]\r\n]+)\]\]").expect("valid wikilink regex"));

static MD_LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\(([^)\s]+)\)").expect("valid md link regex"));

static TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[\s,(])#([A-Za-z][A-Za-z0-9_/-]*)").expect("valid tag regex")
});

static INLINE_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`[^`\r\n]+`").expect("valid inline code regex"));

#[derive(Debug, Clone)]
pub struct ParsedNote {
    pub title: String,
    pub frontmatter: Map<String, Value>,
    pub body: String,
    pub headings: Vec<Heading>,
    pub tags: Vec<String>,
    pub links: Vec<NoteLink>,
}

/// Split optional leading YAML frontmatter (`--- ... ---`) from the Markdown body.
/// Returns `(frontmatter_raw, body)` where `frontmatter_raw` excludes the delimiter lines.
pub fn split_frontmatter_raw(raw: &str) -> (Option<&str>, &str) {
    let normalized = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let rest = if let Some(r) = normalized.strip_prefix("---\n") {
        r
    } else if let Some(r) = normalized.strip_prefix("---\r\n") {
        r
    } else {
        return (None, normalized);
    };

    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == "---" || trimmed == "..." {
            let fm = &rest[..offset];
            let body = &rest[offset + line.len()..];
            return (Some(fm), body);
        }
        offset += line.len();
    }

    // Handle closing delimiter on the final line without trailing newline.
    let trailing = rest[offset..].trim_end_matches(['\r', '\n']);
    if trailing == "---" || trailing == "..." {
        return (Some(&rest[..offset]), "");
    }

    (None, normalized)
}

pub fn parse_frontmatter(raw: &str) -> VaultResult<(Map<String, Value>, &str)> {
    let (fm_raw, body) = split_frontmatter_raw(raw);
    let Some(fm_str) = fm_raw else {
        return Ok((Map::new(), body));
    };
    if fm_str.trim().is_empty() {
        return Ok((Map::new(), body));
    }
    let val: Value = serde_yaml_ng::from_str(fm_str)
        .map_err(|e| VaultError::InvalidFrontmatter(e.to_string()))?;
    match val {
        Value::Object(map) => Ok((map, body)),
        Value::Null => Ok((Map::new(), body)),
        _ => Err(VaultError::InvalidFrontmatter(
            "frontmatter must be a YAML mapping".into(),
        )),
    }
}

/// Render optional YAML frontmatter + Markdown body back into a complete `.md` document.
pub fn render_document(frontmatter: &Map<String, Value>, body: &str) -> VaultResult<String> {
    if frontmatter.is_empty() {
        return Ok(body.to_string());
    }
    let yaml = serde_yaml_ng::to_string(&Value::Object(frontmatter.clone()))?;
    let yaml_trimmed = yaml.trim_start_matches("---\n").trim_end();
    if body.is_empty() {
        Ok(format!("---\n{yaml_trimmed}\n---\n"))
    } else if body.starts_with('\n') {
        Ok(format!("---\n{yaml_trimmed}\n---{body}"))
    } else {
        Ok(format!("---\n{yaml_trimmed}\n---\n{body}"))
    }
}

/// Parse a Markdown note into metadata, headings, tags, and outgoing links.
pub fn parse_markdown(path: &str, raw: &str) -> ParsedNote {
    let (frontmatter, body) = match parse_frontmatter(raw) {
        Ok((fm, body)) => (fm, body),
        Err(_) => (Map::new(), split_frontmatter_raw(raw).1),
    };

    let mut headings = Vec::new();
    let mut tags_set = BTreeSet::new();
    let mut links = Vec::new();

    // Extract tags from frontmatter (`tags: [a, b]` or `tags: "a, b"` or `tag: a`).
    extract_frontmatter_tags(&frontmatter, &mut tags_set);

    let mut in_fence = false;
    let mut fence_char = '`';
    let mut fence_len = 0usize;

    for (idx, raw_line) in body.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim_start();

        if let Some((ch, len)) = detect_fence(trimmed) {
            if !in_fence {
                in_fence = true;
                fence_char = ch;
                fence_len = len;
                continue;
            } else if ch == fence_char && len >= fence_len && trimmed.trim_end().len() == len {
                in_fence = false;
                continue;
            }
        }
        if in_fence {
            continue;
        }

        if let Some((level, text)) = parse_atx_heading(trimmed) {
            headings.push(Heading {
                level,
                text,
                line: line_no,
            });
        }

        // Strip inline code spans before scanning for links and inline tags.
        let cleaned = INLINE_CODE_RE.replace_all(raw_line, "");

        for cap in WIKILINK_RE.captures_iter(&cleaned) {
            if let Some(inner) = cap.get(1)
                && let Some(link) = parse_wikilink_inner(inner.as_str())
            {
                links.push(link);
            }
        }

        for cap in MD_LINK_RE.captures_iter(&cleaned) {
            let label = cap.get(1).map(|m| m.as_str().trim()).unwrap_or("");
            let dest = cap.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            if is_external_url(dest) || dest.is_empty() || dest.starts_with('#') {
                continue;
            }
            let (target_part, heading_part) = match dest.split_once('#') {
                Some((t, h)) => (t, Some(h.to_string())),
                None => (dest, None),
            };
            if target_part.ends_with(".md") || !target_part.contains('.') {
                let resolved_raw = resolve_relative_md_target(path, target_part);
                links.push(NoteLink {
                    target_raw: resolved_raw,
                    target_path: None,
                    alias: if label.is_empty() {
                        None
                    } else {
                        Some(label.to_string())
                    },
                    heading: heading_part,
                });
            }
        }

        for cap in TAG_RE.captures_iter(&cleaned) {
            if let Some(tag) = cap.get(1) {
                tags_set.insert(normalize_tag(tag.as_str()));
            }
        }
    }

    let title = resolve_title(path, &frontmatter, &headings);

    ParsedNote {
        title,
        frontmatter,
        body: body.to_string(),
        headings,
        tags: tags_set.into_iter().collect(),
        links,
    }
}

/// Edit a section identified by a Markdown heading in `raw`.
/// Preserves frontmatter and respects heading hierarchy + fenced code blocks.
pub fn edit_section(
    path: &str,
    raw: &str,
    heading_query: &str,
    new_content: &str,
    mode: SectionEditMode,
    create_if_missing: bool,
) -> VaultResult<String> {
    let target_query = normalize_heading_query(heading_query);
    if target_query.is_empty() {
        return Err(VaultError::InvalidArgument(
            "heading cannot be empty".into(),
        ));
    }

    let (fm_raw, body) = split_frontmatter_raw(raw);
    let prefix_len = raw.len() - body.len();
    let fm_prefix = &raw[..prefix_len];

    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut fence_len = 0usize;

    let mut target_idx: Option<(usize, u8)> = None;
    let mut end_idx: usize = lines.len();

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if let Some((ch, len)) = detect_fence(trimmed) {
            if !in_fence {
                in_fence = true;
                fence_char = ch;
                fence_len = len;
                continue;
            } else if ch == fence_char && len >= fence_len && trimmed.trim_end().len() == len {
                in_fence = false;
                continue;
            }
        }
        if in_fence {
            continue;
        }

        if let Some((level, text)) = parse_atx_heading(trimmed) {
            if let Some((_, target_level)) = target_idx {
                if level <= target_level {
                    end_idx = i;
                    break;
                }
            } else if text.eq_ignore_ascii_case(&target_query) {
                target_idx = Some((i, level));
            }
        }
    }

    let Some((heading_line_idx, _)) = target_idx else {
        if !create_if_missing {
            return Err(VaultError::SectionNotFound {
                path: path.to_string(),
                heading: heading_query.to_string(),
            });
        }

        let clean_heading = heading_query.trim().trim_start_matches('#').trim();
        let mut out = raw.to_string();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if !body.trim().is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&format!("## {clean_heading}\n\n"));
        out.push_str(new_content.trim_matches('\n'));
        out.push('\n');
        return Ok(out);
    };

    let before_and_heading: String = lines[..=heading_line_idx].concat();
    let existing_section: String = lines[heading_line_idx + 1..end_idx].concat();
    let after: String = lines[end_idx..].concat();

    let mut heading_part = before_and_heading;
    if !heading_part.ends_with('\n') {
        heading_part.push('\n');
    }

    let updated_section = match mode {
        SectionEditMode::Replace => {
            if new_content.trim().is_empty() {
                if after.is_empty() {
                    String::new()
                } else {
                    "\n".to_string()
                }
            } else {
                let trimmed = new_content.trim_matches('\n');
                if after.is_empty() {
                    format!("\n{trimmed}\n")
                } else {
                    format!("\n{trimmed}\n\n")
                }
            }
        }
        SectionEditMode::Append => {
            let trimmed_existing = existing_section.trim_end_matches('\n');
            let trimmed_new = new_content.trim_matches('\n');
            if trimmed_existing.trim().is_empty() {
                if after.is_empty() {
                    format!("\n{trimmed_new}\n")
                } else {
                    format!("\n{trimmed_new}\n\n")
                }
            } else if after.is_empty() {
                format!("{trimmed_existing}\n{trimmed_new}\n")
            } else {
                format!("{trimmed_existing}\n{trimmed_new}\n\n")
            }
        }
        SectionEditMode::Prepend => {
            let trimmed_existing = existing_section.trim_matches('\n');
            let trimmed_new = new_content.trim_matches('\n');
            if trimmed_existing.is_empty() {
                if after.is_empty() {
                    format!("\n{trimmed_new}\n")
                } else {
                    format!("\n{trimmed_new}\n\n")
                }
            } else if after.is_empty() {
                format!("\n{trimmed_new}\n{trimmed_existing}\n")
            } else {
                format!("\n{trimmed_new}\n{trimmed_existing}\n\n")
            }
        }
    };

    let _ = fm_raw; // fm_prefix already slices exact original frontmatter bytes
    Ok(format!("{fm_prefix}{heading_part}{updated_section}{after}"))
}

/// Rewrite `[[wikilinks]]` pointing to `old_path` so they point to `new_path`.
/// Returns `(updated_markdown, rewrite_count)`.
pub fn rewrite_wikilinks(raw: &str, old_path: &str, new_path: &str) -> (String, usize) {
    let old_no_ext = strip_md_ext(old_path);
    let old_stem = Path::new(old_no_ext)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(old_no_ext);
    let new_no_ext = strip_md_ext(new_path);

    let mut count = 0usize;
    let updated = WIKILINK_RE.replace_all(raw, |caps: &regex::Captures| {
        let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
        let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let is_embed = full.starts_with('!');

        let (target_and_heading, alias) = match inner.split_once('|') {
            Some((th, a)) => (th, Some(a)),
            None => (inner, None),
        };
        let (target, heading) = match target_and_heading.split_once('#') {
            Some((t, h)) => (t.trim(), Some(h)),
            None => (target_and_heading.trim(), None),
        };

        let target_no_ext = strip_md_ext(target);
        let matches = target_no_ext.eq_ignore_ascii_case(old_no_ext)
            || target_no_ext.eq_ignore_ascii_case(old_stem);

        if !matches {
            return full.to_string();
        }

        count += 1;
        let mut rebuilt = String::new();
        if is_embed {
            rebuilt.push('!');
        }
        rebuilt.push_str("[[");
        rebuilt.push_str(new_no_ext);
        if let Some(h) = heading {
            rebuilt.push('#');
            rebuilt.push_str(h);
        }
        if let Some(a) = alias {
            rebuilt.push('|');
            rebuilt.push_str(a);
        }
        rebuilt.push_str("]]");
        rebuilt
    });

    (updated.into_owned(), count)
}

pub fn strip_md_ext(path: &str) -> &str {
    path.strip_suffix(".md")
        .or_else(|| path.strip_suffix(".MD"))
        .unwrap_or(path)
}

pub fn normalize_tag(raw: &str) -> String {
    raw.trim().trim_start_matches('#').to_lowercase()
}

fn normalize_heading_query(q: &str) -> String {
    q.trim().trim_start_matches('#').trim().to_string()
}

fn detect_fence(trimmed_line: &str) -> Option<(char, usize)> {
    let first = trimmed_line.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed_line.chars().take_while(|&c| c == first).count();
    if count >= 3 {
        Some((first, count))
    } else {
        None
    }
}

fn parse_atx_heading(trimmed_line: &str) -> Option<(u8, String)> {
    let hashes = trimmed_line.chars().take_while(|&c| c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed_line[hashes..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim();
    if text.is_empty() {
        return None;
    }
    Some((hashes as u8, text.to_string()))
}

fn parse_wikilink_inner(inner: &str) -> Option<NoteLink> {
    let (target_and_heading, alias) = match inner.split_once('|') {
        Some((th, a)) => (th.trim(), Some(a.trim().to_string())),
        None => (inner.trim(), None),
    };
    let (target, heading) = match target_and_heading.split_once('#') {
        Some((t, h)) => (
            t.trim(),
            if h.trim().is_empty() {
                None
            } else {
                Some(h.trim().to_string())
            },
        ),
        None => (target_and_heading, None),
    };
    if target.is_empty() {
        return None;
    }
    Some(NoteLink {
        target_raw: target.to_string(),
        target_path: None,
        alias,
        heading,
    })
}

fn extract_frontmatter_tags(frontmatter: &Map<String, Value>, out: &mut BTreeSet<String>) {
    for key in ["tags", "tag"] {
        let Some(val) = frontmatter.get(key) else {
            continue;
        };
        match val {
            Value::String(s) => {
                for part in s.split([',', ' ']) {
                    let norm = normalize_tag(part);
                    if !norm.is_empty() {
                        out.insert(norm);
                    }
                }
            }
            Value::Array(arr) => {
                for item in arr {
                    if let Value::String(s) = item {
                        let norm = normalize_tag(s);
                        if !norm.is_empty() {
                            out.insert(norm);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn resolve_title(path: &str, frontmatter: &Map<String, Value>, headings: &[Heading]) -> String {
    if let Some(Value::String(t)) = frontmatter.get("title")
        && !t.trim().is_empty()
    {
        return t.trim().to_string();
    }
    if let Some(h1) = headings.iter().find(|h| h.level == 1) {
        return h1.text.clone();
    }
    Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string()
}

fn is_external_url(dest: &str) -> bool {
    let lower = dest.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("tel:")
}

fn resolve_relative_md_target(source_path: &str, dest: &str) -> String {
    let clean = dest.trim_start_matches("./");
    if dest.starts_with('/') {
        return dest.trim_start_matches('/').to_string();
    }
    let parent = Path::new(source_path).parent().unwrap_or(Path::new(""));
    let joined = parent.join(clean);
    let mut parts: Vec<String> = Vec::new();
    for comp in joined.components() {
        match comp {
            std::path::Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            std::path::Component::ParentDir => {
                parts.pop();
            }
            _ => {}
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter_links_tags_and_headings() {
        let md = r#"---
title: Architecture Plan
tags:
  - Rust
  - mcp/server
---

# Ignored For Title Because Frontmatter Wins

See [[projects/bitop|Bitop]] and [[Daily Note#Tasks]] and [Spec](./spec.md).
Inline tag #k8s and `#not-a-tag`.

```rust
// #also-not-a-tag
// [[not-a-link]]
// # Not A Heading
```

## Next Steps
- Ship it
"#;
        let parsed = parse_markdown("docs/arch.md", md);
        assert_eq!(parsed.title, "Architecture Plan");
        assert_eq!(parsed.tags, vec!["k8s", "mcp/server", "rust"]);
        assert_eq!(parsed.headings.len(), 2);
        assert_eq!(parsed.headings[1].text, "Next Steps");
        assert_eq!(parsed.links.len(), 3);
        assert_eq!(parsed.links[0].target_raw, "projects/bitop");
        assert_eq!(parsed.links[0].alias.as_deref(), Some("Bitop"));
        assert_eq!(parsed.links[1].target_raw, "Daily Note");
        assert_eq!(parsed.links[1].heading.as_deref(), Some("Tasks"));
        assert_eq!(parsed.links[2].target_raw, "docs/spec.md");
    }

    #[test]
    fn edits_section_replace_append_prepend_and_create() {
        let md = "---\ntitle: Test\n---\n# Test\n\n## Tasks\n- old\n\n## Notes\nkeep me\n";

        let replaced = edit_section(
            "test.md",
            md,
            "Tasks",
            "- new task",
            SectionEditMode::Replace,
            false,
        )
        .unwrap();
        assert!(replaced.contains("## Tasks\n\n- new task\n\n## Notes\nkeep me"));
        assert!(!replaced.contains("- old"));

        let appended = edit_section(
            "test.md",
            md,
            "## Tasks",
            "- added",
            SectionEditMode::Append,
            false,
        )
        .unwrap();
        assert!(appended.contains("- old\n- added\n\n## Notes"));

        let created = edit_section(
            "test.md",
            md,
            "Links",
            "- [[Other]]",
            SectionEditMode::Replace,
            true,
        )
        .unwrap();
        assert!(created.contains("## Links\n\n- [[Other]]\n"));
    }

    #[test]
    fn rewrites_wikilinks_preserving_alias_and_heading() {
        let md = "Check [[old-note#Plan|My Plan]] and [[folder/old-note]] and [[other]].";
        let (out, count) = rewrite_wikilinks(md, "folder/old-note.md", "archive/new-note.md");
        assert_eq!(count, 2);
        assert_eq!(
            out,
            "Check [[archive/new-note#Plan|My Plan]] and [[archive/new-note]] and [[other]]."
        );
    }
}
