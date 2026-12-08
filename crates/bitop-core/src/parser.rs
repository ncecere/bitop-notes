use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::LazyLock;

use percent_encoding::percent_decode_str;
use regex::Regex;
use serde_json::{Map, Value};

use crate::error::{VaultError, VaultResult};
use crate::model::{EditSectionOptions, Heading, NoteLink, SectionEditMode};

static WIKILINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!?\[\[([^\[\]\r\n]+)\]\]").expect("valid wikilink regex"));

static MD_LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"!?\[([^\]]*)\]\(([^)\r\n]+)\)"#).expect("valid md link regex")
});

static MD_REF_DEF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^((?:[ ]{0,3}>[ \t]*)*[ ]{0,3}\[([^\]\r\n]+)\]:[ \t]*)(.*?)(\r?\n?)$")
        .expect("valid md ref def regex")
});

static TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[\s,(])#([A-Za-z][A-Za-z0-9_/-]*)").expect("valid tag regex")
});

static INLINE_CODE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`+[^`\r\n]+`+").expect("valid inline code regex"));

#[derive(Debug, Clone)]
pub struct ParsedNote {
    pub title: String,
    pub frontmatter: Map<String, Value>,
    pub body: String,
    pub headings: Vec<Heading>,
    pub tags: Vec<String>,
    pub aliases: Vec<String>,
    pub starred: bool,
    pub links: Vec<NoteLink>,
}

/// Internal located heading span in `body.split_inclusive('\n')`.
#[derive(Debug, Clone)]
struct LocatedHeading {
    level: u8,
    text: String,
    heading_path: String,
    start_line_idx: usize,
    start_col: usize,
    /// Inclusive end line index of the heading itself (`start_line_idx` for ATX, underline line for Setext).
    heading_end_idx: usize,
    /// Exclusive end line index of the enclosing Markdown container (`lines.len()` for top-level headings,
    /// or the parent blockquote/list/footnote-definition's exclusive end line for nested headings).
    container_end_idx: usize,
    /// Full container prefix to prepend to content lines inside this heading's enclosing containers
    /// (combining `> ` for blockquotes/alerts, exact list-item indents, and 4-space footnote indents).
    line_prefix: String,
    /// Prefix to write on blank separator lines inside this container (e.g. `">"` or `"> >"` for
    /// blockquotes, `""` for pure-indent list/footnote containers).
    blank_line_prefix: String,
    file_line: usize,
    body_line: usize,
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

/// Count how many lines precede `body` in `raw` (frontmatter lines).
pub fn frontmatter_line_count(raw: &str, body: &str) -> usize {
    let prefix_len = raw.len().saturating_sub(body.len());
    raw[..prefix_len].bytes().filter(|&b| b == b'\n').count()
}

/// Validate frontmatter syntax when a note begins with `---` frontmatter delimiters.
pub fn validate_frontmatter(raw: &str) -> VaultResult<()> {
    let _ = parse_frontmatter(raw)?;
    Ok(())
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
/// Preserves frontmatter insertion order (via `serde_json` `preserve_order`).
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

/// Canonical wikilink target lookup shared across the SQLite link index and the HTML renderer.
/// Resolution priority:
/// 1. Exact path (case-insensitive)
/// 2. Path without `.md` extension
/// 3. Unique file stem/basename
/// 4. Unique note title
/// 5. Unique alias from YAML frontmatter
pub fn build_canonical_target_map(entries: &[(String, String, Vec<String>)]) -> HashMap<String, String> {
    let mut exact_ci: HashMap<String, String> = HashMap::new();
    let mut no_ext_ci: HashMap<String, String> = HashMap::new();
    let mut stem_ci: HashMap<String, Vec<String>> = HashMap::new();
    let mut title_ci: HashMap<String, Vec<String>> = HashMap::new();
    let mut alias_ci: HashMap<String, Vec<String>> = HashMap::new();

    for (path, title, aliases) in entries {
        let lower = path.to_ascii_lowercase();
        let no_ext = strip_md_ext(&lower).to_string();
        let stem = Path::new(&no_ext)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&no_ext)
            .to_string();
        exact_ci.insert(lower, path.clone());
        no_ext_ci.insert(no_ext, path.clone());
        stem_ci.entry(stem).or_default().push(path.clone());

        let t = title.trim().to_ascii_lowercase();
        if !t.is_empty() {
            title_ci.entry(t).or_default().push(path.clone());
        }
        for alias in aliases {
            let a = alias.trim().to_ascii_lowercase();
            if !a.is_empty() {
                alias_ci.entry(a).or_default().push(path.clone());
            }
        }
    }

    let mut out = HashMap::new();
    // Insert lowest-priority first so higher-priority keys always win.
    for (k, v) in alias_ci {
        if v.len() == 1 {
            out.insert(k, v[0].clone());
        }
    }
    for (k, v) in title_ci {
        if v.len() == 1 {
            out.insert(k, v[0].clone());
        }
    }
    for (k, v) in stem_ci {
        if v.len() == 1 {
            out.insert(k, v[0].clone());
        }
    }
    for (k, v) in no_ext_ci {
        out.insert(k, v);
    }
    for (k, v) in exact_ci {
        out.insert(k, v);
    }
    out
}

/// Strict exact-path lookup map (`exact path` and `path without .md`) used for standard
/// Markdown relative links `[label](path.md)` so a broken relative path NEVER silently
/// falls back to an unrelated note sharing only a filename stem or alias.
pub fn build_exact_path_map(entries: &[(String, String, Vec<String>)]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (path, _, _) in entries {
        let lower = path.to_ascii_lowercase();
        let no_ext = strip_md_ext(&lower).to_string();
        out.insert(no_ext, path.clone());
        out.insert(lower, path.clone());
    }
    out
}

pub fn resolve_wikilink_target<'a>(
    lookup: &'a HashMap<String, String>,
    target_raw: &str,
) -> Option<&'a str> {
    let norm = target_raw
        .trim()
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    if norm.is_empty() {
        return None;
    }
    let norm_no_ext = strip_md_ext(&norm);
    lookup
        .get(&norm)
        .or_else(|| lookup.get(norm_no_ext))
        .map(String::as_str)
}

fn comrak_core_options() -> comrak::Options<'static> {
    let mut opts = comrak::Options::default();
    opts.extension.table = true;
    opts.extension.strikethrough = true;
    opts.extension.tasklist = true;
    opts.extension.autolink = true;
    opts.extension.footnotes = true;
    opts.extension.alerts = true;
    opts
}

/// Expand inline wikilink/embed/highlight tokens in raw heading text to their rendered display text
/// (`[[target|Alias]]` -> `Alias`, `[[target]]` -> `target`, `==Shine==` -> `Shine`), so `bitop-core`
/// heading paths/lookups and `bitop-web` outline/anchor IDs agree 100%.
pub fn expand_inline_heading_display_text(raw: &str) -> String {
    if !raw.contains("[[") && !raw.contains("==") {
        return raw.to_string();
    }
    let after_wiki = WIKILINK_RE
        .replace_all(raw, |caps: &regex::Captures| {
            let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let (th, alias) = match inner.split_once('|') {
                Some((a, b)) => (a.trim(), Some(b.trim())),
                None => (inner.trim(), None),
            };
            if let Some(a) = alias {
                return a.to_string();
            }
            let (t, h) = match th.split_once('#') {
                Some((a, b)) => (a.trim(), Some(b.trim())),
                None => (th, None),
            };
            if t.is_empty() {
                h.unwrap_or("").to_string()
            } else {
                t.to_string()
            }
        })
        .into_owned();
    let mut out = String::with_capacity(after_wiki.len());
    let mut rest = after_wiki.as_str();
    while let Some(start) = rest.find("==") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("==")
            && end > 0
            && !after_open[..end].contains('\n')
        {
            out.push_str(&after_open[..end]);
            rest = &after_open[end + 2..];
            continue;
        }
        out.push_str("==");
        rest = after_open;
    }
    out.push_str(rest);
    out
}

fn collect_comrak_plain_text<'a>(node: &'a comrak::nodes::AstNode<'a>) -> String {
    let mut out = String::new();
    for desc in node.descendants() {
        match &desc.data.borrow().value {
            comrak::nodes::NodeValue::Text(t) => {
                out.push_str(&expand_inline_heading_display_text(t))
            }
            comrak::nodes::NodeValue::Code(c) => out.push_str(&c.literal),
            comrak::nodes::NodeValue::SoftBreak | comrak::nodes::NodeValue::LineBreak => {
                out.push(' ')
            }
            _ => {}
        }
    }
    out
}

/// Measure a single list/task item's exact CommonMark content indentation from its own source line
/// (so a padded item like `-   [ ] task` gets 4 spaces even if the first item in the list used `- `).
fn measure_list_item_indent_from_line(
    line: &str,
    outer_bq_depth: usize,
    outer_indent_spaces: usize,
) -> Option<usize> {
    let mut s = line.trim_end_matches(['\r', '\n']);
    for _ in 0..outer_bq_depth {
        let t = s.trim_start_matches(' ');
        if let Some(after) = t.strip_prefix('>') {
            s = after.strip_prefix(' ').unwrap_or(after);
        } else {
            break;
        }
    }
    // Strip already-accumulated enclosing indent columns
    let mut skipped_cols = 0usize;
    let mut byte_idx = 0usize;
    for ch in s.chars() {
        if skipped_cols >= outer_indent_spaces {
            break;
        }
        match ch {
            ' ' => {
                skipped_cols += 1;
                byte_idx += 1;
            }
            '\t' => {
                skipped_cols = (skipped_cols / 4 + 1) * 4;
                byte_idx += 1;
            }
            _ => break,
        }
    }
    let rest = &s[byte_idx..];
    let lead_spaces = rest.chars().take_while(|&c| c == ' ').count();
    let after_lead = &rest[lead_spaces..];
    let bytes = after_lead.as_bytes();
    let marker_len = if bytes.len() >= 2
        && matches!(bytes[0], b'-' | b'*' | b'+')
        && matches!(bytes[1], b' ' | b'\t')
    {
        1
    } else {
        let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        if (1..=9).contains(&digits)
            && bytes.len() >= digits + 2
            && matches!(bytes[digits], b'.' | b')')
            && matches!(bytes[digits + 1], b' ' | b'\t')
        {
            digits + 1
        } else {
            return None;
        }
    };
    let after_marker = &after_lead[marker_len..];
    let mut post_cols = 0usize;
    for ch in after_marker.chars() {
        match ch {
            ' ' => post_cols += 1,
            '\t' => {
                let col = outer_indent_spaces + lead_spaces + marker_len + post_cols;
                post_cols += (col / 4 + 1) * 4 - col;
            }
            _ => break,
        }
    }
    if post_cols == 0 {
        return None;
    }
    // CommonMark §5.2: if >= 5 spaces follow the marker (indented code), content indent is marker + 1.
    let effective_post = if post_cols >= 5 { 1 } else { post_cols };
    Some(lead_spaces + marker_len + effective_post)
}

/// Locate all ATX and Setext headings in `body` using Comrak's exact CommonMark AST,
/// guaranteeing 100% parity with the Web UI outline (including headings inside blockquotes
/// and excluding 4-space paragraph continuations and code blocks), sorted strictly in
/// ascending source-line order and bounded by each heading's enclosing container.
fn locate_headings(body: &str, fm_line_offset: usize) -> Vec<LocatedHeading> {
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let mut out = Vec::new();
    if lines.is_empty() {
        return out;
    }

    let arena = comrak::Arena::new();
    let opts = comrak_core_options();
    let root = comrak::parse_document(&arena, body, &opts);

    // Collect in AST traversal order first, then sort by source line (Comrak moves FootnoteDefinitions
    // to the end of the AST in reference order, which could otherwise place headings out of source order!).
    struct RawHeading {
        level: u8,
        start_line: usize,
        start_col: usize,
        end_line: usize,
        container_end_idx: usize,
        line_prefix: String,
        blank_line_prefix: String,
        text: String,
    }
    let mut raw_headings: Vec<RawHeading> = Vec::new();

    for desc in root.descendants() {
        let (level, start_line, start_col, end_line) = {
            let data = desc.data.borrow();
            match data.value {
                comrak::nodes::NodeValue::Heading(ref h) => (
                    h.level,
                    data.sourcepos.start.line,
                    data.sourcepos.start.column,
                    data.sourcepos.end.line,
                ),
                _ => continue,
            }
        };
        if start_line == 0 || start_line > lines.len() {
            continue;
        }
        let text = collect_comrak_plain_text(desc).trim().to_string();
        if text.is_empty() {
            continue;
        }
        // Bound section reads/edits strictly to the enclosing Markdown container AND compute the
        // exact ancestor container prefix (blockquotes, nested blockquotes, list items, task items,
        // footnotes, and mixed `> -` combinations) from outermost to innermost!
        let mut container_end_idx = lines.len();
        let mut ancestors = Vec::new();
        let mut cur_parent = desc.parent();
        while let Some(p) = cur_parent {
            let p_data = p.data.borrow();
            if matches!(p_data.value, comrak::nodes::NodeValue::Document) {
                break;
            }
            let p_end = p_data.sourcepos.end.line;
            if p_end >= start_line {
                container_end_idx = container_end_idx.min(p_end.min(lines.len()));
            }
            drop(p_data);
            ancestors.push(p);
            cur_parent = p.parent();
        }
        let mut line_prefix = String::new();
        let mut blank_line_prefix = String::new();
        let mut bq_depth = 0usize;
        let mut spaces_since_bq = 0usize;
        for anc in ancestors.iter().rev() {
            let anc_data = anc.data.borrow();
            match anc_data.value {
                comrak::nodes::NodeValue::BlockQuote | comrak::nodes::NodeValue::Alert(_) => {
                    line_prefix.push_str("> ");
                    blank_line_prefix = line_prefix.trim_end().to_string();
                    bq_depth += 1;
                    spaces_since_bq = 0;
                }
                comrak::nodes::NodeValue::Item(ref nl) => {
                    let indent = anc_data
                        .sourcepos
                        .start
                        .line
                        .checked_sub(1)
                        .and_then(|idx| lines.get(idx))
                        .and_then(|l| measure_list_item_indent_from_line(l, bq_depth, spaces_since_bq))
                        .unwrap_or(nl.marker_offset + nl.padding);
                    for _ in 0..indent {
                        line_prefix.push(' ');
                    }
                    spaces_since_bq += indent;
                }
                comrak::nodes::NodeValue::TaskItem(_) => {
                    let fallback = anc.parent().and_then(|list_node| {
                        if let comrak::nodes::NodeValue::List(ref nl) =
                            list_node.data.borrow().value
                        {
                            Some(nl.marker_offset + nl.padding)
                        } else {
                            None
                        }
                    });
                    let indent = anc_data
                        .sourcepos
                        .start
                        .line
                        .checked_sub(1)
                        .and_then(|idx| lines.get(idx))
                        .and_then(|l| measure_list_item_indent_from_line(l, bq_depth, spaces_since_bq))
                        .or(fallback)
                        .unwrap_or(2);
                    for _ in 0..indent {
                        line_prefix.push(' ');
                    }
                    spaces_since_bq += indent;
                }
                comrak::nodes::NodeValue::FootnoteDefinition(_) => {
                    line_prefix.push_str("    ");
                    spaces_since_bq += 4;
                }
                _ => {}
            }
        }

        raw_headings.push(RawHeading {
            level,
            start_line,
            start_col,
            end_line,
            container_end_idx,
            line_prefix,
            blank_line_prefix,
            text,
        });
    }

    raw_headings.sort_by_key(|h| (h.start_line, h.start_col));

    let mut stack: Vec<(u8, String)> = Vec::new();
    for rh in raw_headings {
        let start_idx = rh.start_line - 1;
        let end_idx = rh.end_line.max(rh.start_line).min(lines.len()) - 1;
        let heading_path = push_heading_stack(&mut stack, rh.level, &rh.text);
        out.push(LocatedHeading {
            level: rh.level,
            text: rh.text,
            heading_path,
            start_line_idx: start_idx,
            start_col: rh.start_col,
            heading_end_idx: end_idx,
            container_end_idx: rh.container_end_idx.max(end_idx + 1).min(lines.len()),
            line_prefix: rh.line_prefix,
            blank_line_prefix: rh.blank_line_prefix,
            file_line: rh.start_line + fm_line_offset,
            body_line: rh.start_line,
        });
    }

    out
}

fn push_heading_stack(stack: &mut Vec<(u8, String)>, level: u8, text: &str) -> String {
    while let Some((last_level, _)) = stack.last() {
        if *last_level >= level {
            stack.pop();
        } else {
            break;
        }
    }
    stack.push((level, text.to_string()));
    stack
        .iter()
        .map(|(_, t)| t.as_str())
        .collect::<Vec<_>>()
        .join(" > ")
}

/// Parse a Markdown note into metadata, headings, tags, aliases, starred flag, and outgoing links.
pub fn parse_markdown(path: &str, raw: &str) -> ParsedNote {
    let (frontmatter, body) = match parse_frontmatter(raw) {
        Ok((fm, body)) => (fm, body),
        Err(_) => (Map::new(), split_frontmatter_raw(raw).1),
    };
    let fm_line_offset = frontmatter_line_count(raw, body);

    let located = locate_headings(body, fm_line_offset);
    let headings: Vec<Heading> = located
        .into_iter()
        .map(|h| Heading {
            level: h.level,
            text: h.text,
            line: h.file_line,
            file_line: h.file_line,
            body_line: h.body_line,
            heading_path: h.heading_path,
        })
        .collect();

    let mut tags_set = BTreeSet::new();
    let mut links = Vec::new();

    extract_frontmatter_tags(&frontmatter, &mut tags_set);
    let aliases = extract_frontmatter_aliases(&frontmatter);
    let starred = extract_frontmatter_starred(&frontmatter);

    let code_lines = code_block_lines(body);
    let mut pending_ref_label: Option<String> = None;

    for (line_idx, raw_line) in body.lines().enumerate() {
        if code_lines.get(line_idx).copied().unwrap_or(false) {
            pending_ref_label = None;
            continue;
        }

        // Check CommonMark 2-line reference link definition continuation (`[ref]:\n  dest.md "title"`).
        if let Some(ref_label) = pending_ref_label.take() {
            let cont = strip_blockquote_prefixes(raw_line).trim();
            if !cont.is_empty() && try_push_ref_def_link(path, &ref_label, cont, &mut links) {
                continue;
            }
        }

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
            let raw_dest = cap.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            let dest = extract_markdown_link_dest(raw_dest);
            if dest.is_empty()
                || dest.starts_with('#')
                || dest.starts_with('&')
                || has_uri_scheme(dest)
                || dest.contains('(')
                || dest.contains(')')
            {
                continue;
            }
            let decoded_dest = percent_decode_str(dest).decode_utf8_lossy();
            let (target_part, heading_part) = match decoded_dest.split_once('#') {
                Some((t, h)) => (t.trim(), if h.trim().is_empty() { None } else { Some(h.trim().to_string()) }),
                None => (decoded_dest.trim(), None),
            };
            if target_part.is_empty() {
                continue;
            }
            if target_part.ends_with(".md")
                || target_part.ends_with(".MD")
                || !target_part.contains('.')
            {
                let resolved_raw = resolve_relative_md_target_strict(path, target_part)
                    .unwrap_or_else(|| target_part.to_string());
                links.push(NoteLink {
                    target_raw: resolved_raw,
                    target_path: None,
                    alias: if label.is_empty() {
                        None
                    } else {
                        Some(label.to_string())
                    },
                    heading: heading_part,
                    is_markdown: true,
                });
            }
        }

        // Also index CommonMark reference-style link definitions:
        // `[ref]: path.md#Heading "Title"`, `[ref]:path.md`, `> [ref]: path.md`, and 2-line `[ref]:\n  path.md`.
        let mut was_valid_ref_def = false;
        if let Some(cap) = MD_REF_DEF_RE.captures(raw_line) {
            let ref_label = cap.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            let raw_rest = cap.get(3).map(|m| m.as_str().trim()).unwrap_or("");
            if !ref_label.is_empty() && !ref_label.starts_with('^') {
                if raw_rest.is_empty() {
                    pending_ref_label = Some(ref_label.to_string());
                    was_valid_ref_def = true;
                } else if try_push_ref_def_link(path, ref_label, raw_rest, &mut links) {
                    was_valid_ref_def = true;
                }
            }
        }

        // Mask out `[[wikilinks]]` and `[md](links)` before extracting `#tags` so
        // in-note anchor links like `[ref](#fn-reference)` NEVER get indexed as tags!
        if !was_valid_ref_def {
            let masked_wiki = mask_regex_matches(&cleaned, &WIKILINK_RE);
            let masked_links = mask_regex_matches(&masked_wiki, &MD_LINK_RE);
            for cap in TAG_RE.captures_iter(&masked_links) {
                if let Some(tag) = cap.get(1) {
                    tags_set.insert(normalize_tag(tag.as_str()));
                }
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
        aliases,
        starred,
        links,
    }
}

fn find_matching_heading(
    path: &str,
    headings: &[LocatedHeading],
    heading_query: &str,
    occurrence: Option<usize>,
) -> VaultResult<Option<usize>> {
    // Validate 1-based occurrence upfront so `occurrence: 0` is ALWAYS rejected even when
    // the heading does not exist (e.g. `edit_section(..., occurrence=0, create_if_missing=true)`).
    if occurrence == Some(0) {
        return Err(VaultError::InvalidArgument(
            "occurrence is 1-based and must be >= 1".into(),
        ));
    }

    let raw_query = heading_query.trim();
    let is_path_query = raw_query.contains('>');

    let normalized_path_query: Vec<String> = if is_path_query {
        let mut parts = Vec::new();
        for seg in raw_query.split('>') {
            let norm = normalize_heading_query(seg);
            if norm.is_empty() {
                return Err(VaultError::InvalidArgument(format!(
                    "invalid heading path '{raw_query}': heading segments around '>' cannot be empty"
                )));
            }
            parts.push(norm);
        }
        parts
    } else {
        Vec::new()
    };
    let single_query = normalize_heading_query(raw_query);

    let mut matches: Vec<usize> = Vec::new();
    for (idx, h) in headings.iter().enumerate() {
        let matched = if is_path_query {
            let parts: Vec<String> = h
                .heading_path
                .split(" > ")
                .map(normalize_heading_query)
                .collect();
            parts.len() >= normalized_path_query.len()
                && parts[parts.len() - normalized_path_query.len()..]
                    .iter()
                    .zip(&normalized_path_query)
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
        } else {
            h.text.eq_ignore_ascii_case(&single_query)
        };
        if matched {
            matches.push(idx);
        }
    }

    if matches.is_empty() {
        return Ok(None);
    }

    if let Some(occ) = occurrence {
        if occ == 0 {
            return Err(VaultError::InvalidArgument(
                "occurrence is 1-based and must be >= 1".into(),
            ));
        }
        if occ > matches.len() {
            return Err(VaultError::InvalidArgument(format!(
                "occurrence {occ} is out of range for heading '{heading_query}' (found {} match(es))",
                matches.len()
            )));
        }
        return Ok(Some(matches[occ - 1]));
    }

    if matches.len() > 1 {
        let candidates: Vec<String> = matches
            .iter()
            .enumerate()
            .map(|(n, &idx)| {
                let h = &headings[idx];
                format!(
                    "#{} '{}' (line {})",
                    n + 1,
                    h.heading_path,
                    h.file_line
                )
            })
            .collect();
        let candidates_hint = candidates.join(", ");
        return Err(VaultError::AmbiguousHeading {
            path: path.to_string(),
            heading: heading_query.to_string(),
            count: matches.len(),
            candidates,
            candidates_hint,
        });
    }

    Ok(Some(matches[0]))
}

/// Backward-compatible wrapper for editing a section with default safe options
/// (preserves child subsections on replace, rejects ambiguous headings).
pub fn edit_section(
    path: &str,
    raw: &str,
    heading_query: &str,
    new_content: &str,
    mode: SectionEditMode,
    create_if_missing: bool,
) -> VaultResult<String> {
    edit_section_with_options(
        path,
        raw,
        heading_query,
        new_content,
        &EditSectionOptions {
            mode,
            create_if_missing,
            include_subsections: false,
            occurrence: None,
        },
    )
}

/// Edit a section identified by a Markdown heading (ATX or Setext) or hierarchical heading path (`Parent > Child`).
pub fn edit_section_with_options(
    path: &str,
    raw: &str,
    heading_query: &str,
    new_content: &str,
    opts: &EditSectionOptions,
) -> VaultResult<String> {
    let target_query = normalize_heading_query(heading_query);
    if target_query.is_empty() {
        return Err(VaultError::InvalidArgument(
            "heading cannot be empty".into(),
        ));
    }

    let (_, body) = split_frontmatter_raw(raw);
    let prefix_len = raw.len() - body.len();
    let fm_prefix = &raw[..prefix_len];
    let fm_line_offset = frontmatter_line_count(raw, body);

    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let headings = locate_headings(body, fm_line_offset);

    let match_idx = find_matching_heading(path, &headings, heading_query, opts.occurrence)?;

    let Some(h_idx) = match_idx else {
        if !opts.create_if_missing {
            let available: Vec<String> = headings.iter().map(|h| h.heading_path.clone()).collect();
            let available_hint = if available.is_empty() {
                " (note has no headings)".to_string()
            } else {
                format!("; available headings: {}", available.join(", "))
            };
            return Err(VaultError::SectionNotFound {
                path: path.to_string(),
                heading: heading_query.to_string(),
                available,
                available_hint,
            });
        }

        if let Some(occ) = opts.occurrence
            && occ > 1
        {
            return Err(VaultError::InvalidArgument(format!(
                "cannot create occurrence {occ} of missing section '{heading_query}'; omit occurrence or use occurrence=1 when creating a new section"
            )));
        }

        // Support hierarchical creation (`Parent > Missing`) by inserting under the matching
        // parent heading at `parent.level + 1` (carrying container prefix if nested), OR top-level
        // `## Heading` when no `>` hierarchy was specified.
        let (out, expected_heading_line_idx, after_check_info) =
            if let Some((parent_query, leaf_raw)) = heading_query.rsplit_once('>') {
            let parent_query = parent_query.trim();
            let leaf_heading = leaf_raw.trim().trim_start_matches('#').trim();
            if leaf_heading.is_empty() {
                return Err(VaultError::InvalidArgument(
                    "section heading cannot be empty".to_string(),
                ));
            }
            let Some(p_idx) = find_matching_heading(path, &headings, parent_query, None)? else {
                let available: Vec<String> =
                    headings.iter().map(|h| h.heading_path.clone()).collect();
                let available_hint = if available.is_empty() {
                    " (note has no headings)".to_string()
                } else {
                    format!("; available headings: {}", available.join(", "))
                };
                return Err(VaultError::SectionNotFound {
                    path: path.to_string(),
                    heading: parent_query.to_string(),
                    available,
                    available_hint,
                });
            };
            let parent = &headings[p_idx];
            if parent.level >= 6 {
                return Err(VaultError::InvalidArgument(format!(
                    "cannot create child section '{leaf_heading}' under level-6 heading '{}'; Markdown headings have a maximum depth of 6",
                    parent.text
                )));
            }
            let child_level = (parent.level + 1) as usize;
            let hashes = "#".repeat(child_level);
            let mut parent_end = parent.container_end_idx;
            for h in &headings[p_idx + 1..] {
                if h.start_line_idx >= parent.container_end_idx {
                    break;
                }
                if h.level <= parent.level {
                    parent_end = h.start_line_idx;
                    break;
                }
            }
            let mut before_part: String = lines[..parent_end].concat();
            let after_part: String = lines[parent_end..].concat();
            if !before_part.is_empty() && !before_part.ends_with('\n') {
                before_part.push('\n');
            }
            if parent.line_prefix.is_empty() {
                if !before_part.trim().is_empty() && !before_part.ends_with("\n\n") {
                    before_part.push('\n');
                }
                let expected_line = before_part.bytes().filter(|&b| b == b'\n').count();
                let mut inserted = format!("{hashes} {leaf_heading}\n\n");
                let body_trimmed = new_content.trim_matches('\n');
                if !body_trimmed.is_empty() {
                    inserted.push_str(body_trimmed);
                    inserted.push('\n');
                }
                if !after_part.is_empty() && !after_part.starts_with('\n') {
                    inserted.push('\n');
                }
                let after_start_line = before_part.len() + inserted.len();
                let full_body = format!("{before_part}{inserted}{after_part}");
                let after_line_idx = full_body[..after_start_line]
                    .bytes()
                    .filter(|&b| b == b'\n')
                    .count();
                (
                    format!("{fm_prefix}{full_body}"),
                    expected_line,
                    Some((parent_end, after_line_idx, after_part)),
                )
            } else {
                let pfx = &parent.line_prefix;
                let bpfx = &parent.blank_line_prefix;
                if bpfx.is_empty() {
                    if !before_part.ends_with("\n\n") {
                        before_part.push('\n');
                    }
                } else if !before_part.trim_end_matches('\n').ends_with(bpfx.as_str()) {
                    before_part.push_str(&format!("{bpfx}\n"));
                }
                let expected_line = before_part.bytes().filter(|&b| b == b'\n').count();
                let mut inserted = format!("{pfx}{hashes} {leaf_heading}\n");
                let body_trimmed = new_content.trim_matches('\n');
                if !body_trimmed.is_empty() {
                    if bpfx.is_empty() {
                        inserted.push('\n');
                    } else {
                        inserted.push_str(&format!("{bpfx}\n"));
                    }
                    for l in body_trimmed.lines() {
                        if l.trim().is_empty() {
                            if !bpfx.is_empty() {
                                inserted.push_str(bpfx);
                            }
                            inserted.push('\n');
                        } else if l.starts_with(pfx.as_str()) {
                            inserted.push_str(l);
                            inserted.push('\n');
                        } else {
                            inserted.push_str(pfx);
                            inserted.push_str(l);
                            inserted.push('\n');
                        }
                    }
                }
                if !after_part.is_empty() && !after_part.starts_with('\n') && bpfx.is_empty() {
                    inserted.push('\n');
                }
                let after_start_line = before_part.len() + inserted.len();
                let full_body = format!("{before_part}{inserted}{after_part}");
                let after_line_idx = full_body[..after_start_line]
                    .bytes()
                    .filter(|&b| b == b'\n')
                    .count();
                (
                    format!("{fm_prefix}{full_body}"),
                    expected_line,
                    Some((parent_end, after_line_idx, after_part)),
                )
            }
        } else {
            let clean_heading = heading_query.trim().trim_start_matches('#').trim();
            let mut body_out = body.to_string();
            if !body_out.is_empty() && !body_out.ends_with('\n') {
                body_out.push('\n');
            }
            if (!body_out.trim().is_empty() && !body_out.ends_with("\n\n"))
                || (body_out.trim().is_empty()
                    && !fm_prefix.is_empty()
                    && !body_out.starts_with('\n'))
            {
                body_out.push('\n');
            }
            let expected_line = body_out.bytes().filter(|&b| b == b'\n').count();
            body_out.push_str(&format!("## {clean_heading}\n\n"));
            let trimmed_new = new_content.trim_matches('\n');
            if !trimmed_new.is_empty() {
                body_out.push_str(trimmed_new);
                body_out.push('\n');
            }
            (format!("{fm_prefix}{body_out}"), expected_line, None)
        };

        // Verify the newly inserted heading ACTUALLY parsed at its exact inserted line, that
        // the requested heading query uniquely resolves to it (even when occurrence=1 was passed!),
        // AND that any subsequent sections (`after_part`) were NOT swallowed or reparented by an
        // unclosed code fence or HTML block in `new_content`!
        let (_, new_body) = split_frontmatter_raw(&out);
        let new_headings = locate_headings(new_body, fm_line_offset);
        let parsed_at_expected_line = new_headings
            .iter()
            .any(|h| h.start_line_idx == expected_heading_line_idx);
        if !parsed_at_expected_line {
            return Err(VaultError::InvalidArgument(format!(
                "cannot create section '{heading_query}' because an unclosed code fence or block swallows the new heading; close the open block first"
            )));
        }
        match find_matching_heading(path, &new_headings, heading_query, None) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return Err(VaultError::InvalidArgument(format!(
                    "created section '{heading_query}' could not be resolved at the requested path or occurrence"
                )));
            }
            Err(VaultError::AmbiguousHeading { .. }) => {
                return Err(VaultError::InvalidArgument(format!(
                    "created section '{heading_query}' is ambiguous because the supplied content also introduces a matching heading"
                )));
            }
            Err(e) => return Err(e),
        }
        if let Some((orig_after_idx, new_after_idx, after_part)) = after_check_info {
            let after_orig: Vec<(u8, String, String)> = headings
                .iter()
                .filter(|h| h.start_line_idx >= orig_after_idx)
                .map(|h| (h.level, h.text.to_lowercase(), h.heading_path.to_lowercase()))
                .collect();
            if !after_orig.is_empty() {
                let after_new: Vec<(u8, String, String)> = new_headings
                    .iter()
                    .filter(|h| h.start_line_idx >= new_after_idx)
                    .map(|h| (h.level, h.text.to_lowercase(), h.heading_path.to_lowercase()))
                    .collect();
                if after_new != after_orig {
                    return Err(VaultError::InvalidArgument(format!(
                        "creating section '{heading_query}' leaves an unclosed code fence or alters subsequent headings; close any open code blocks"
                    )));
                }
            }
            if let Some(rel_non_empty) = after_part.lines().position(|l| !l.trim().is_empty()) {
                let orig_code = code_block_lines(body);
                let new_code = code_block_lines(new_body);
                let orig_in_code = orig_code
                    .get(orig_after_idx + rel_non_empty)
                    .copied()
                    .unwrap_or(false);
                let new_in_code = new_code
                    .get(new_after_idx + rel_non_empty)
                    .copied()
                    .unwrap_or(false);
                if !orig_in_code && new_in_code {
                    return Err(VaultError::InvalidArgument(format!(
                        "creating section '{heading_query}' leaves an unclosed code block that swallows subsequent content"
                    )));
                }
            }
        }
        return Ok(out);
    };

    let target = &headings[h_idx];
    let heading_end_idx = target.heading_end_idx;

    // Determine end boundary of the edited slice (always bounded by `target.container_end_idx`
    // so editing a heading inside a blockquote, list item, or footnote definition NEVER deletes
    // prose outside that container!):
    // - Replace with `include_subsections = false`: stops at the FIRST following heading inside the container
    //   so child subsections (`###` under `##`) are preserved — UNLESS the replacement itself carries
    //   child subsections (e.g. a verbatim `read_note(section="Parent")` -> `edit_section` round-trip),
    //   in which case we expand to `full_section_end_idx` so children are NEVER duplicated!
    // - Replace with `include_subsections = true` or Append/Prepend: stops at the next sibling/parent heading
    //   inside the container (or the container's end).
    let container_end = target.container_end_idx;
    let direct_end_idx = headings
        .get(h_idx + 1)
        .filter(|next| next.start_line_idx < container_end)
        .map(|next| next.start_line_idx)
        .unwrap_or(container_end);
    let full_section_end_idx = headings[h_idx + 1..]
        .iter()
        .find(|next| next.start_line_idx < container_end && next.level <= target.level)
        .map(|next| next.start_line_idx)
        .unwrap_or(container_end);

    let effective_content: &str = if matches!(opts.mode, SectionEditMode::Replace) {
        let heading_lines = &lines[target.start_line_idx..=heading_end_idx];
        let trimmed_start = new_content.trim_start_matches(['\r', '\n']);
        let cand_lines: Vec<&str> = trimmed_start.split_inclusive('\n').collect();
        let heading_matches = cand_lines.len() >= heading_lines.len()
            && heading_lines.iter().enumerate().all(|(i, orig_line)| {
                let orig = orig_line.trim_end_matches(['\r', '\n']);
                let cand = cand_lines[i].trim_end_matches(['\r', '\n']);
                cand == orig
                    || (!target.line_prefix.is_empty()
                        && orig.strip_prefix(&target.line_prefix) == Some(cand))
                    || (i == 0
                        && target.start_col > 1
                        && orig.is_char_boundary(target.start_col - 1)
                        && &orig[target.start_col - 1..] == cand)
            });
        if heading_matches {
            let strip_bytes: usize = cand_lines[..heading_lines.len()]
                .iter()
                .map(|l| l.len())
                .sum();
            &trimmed_start[strip_bytes..]
        } else {
            new_content
        }
    } else {
        new_content
    };

    // Exact verbatim no-op check against the full section (works inside top-level, blockquotes,
    // wide ordered lists, and 4-space footnotes without reparsing outside the container!).
    let full_existing: String = lines[heading_end_idx + 1..full_section_end_idx].concat();
    if matches!(opts.mode, SectionEditMode::Replace)
        && effective_content.trim_end_matches(['\r', '\n'])
            == full_existing.trim_end_matches(['\r', '\n'])
    {
        return Ok(raw.to_string());
    }

    // Safe subsection handling for `mode=Replace` with `include_subsections=false`:
    // NEVER silently delete existing child subsections and NEVER silently reparent them!
    // - Strip container prefix (if present) before inspecting replacement headings so 4-space
    //   footnote / wide list children aren't misread as indented code.
    // - Reject headings at/above `target.level` while existing children are preserved.
    // - Match existing children as a hierarchy-aware multiset keyed on
    //   `(level, text_lower, rel_heading_path_lower, rel_line_prefix)` so duplicate sibling
    //   titles (`### A`, `### A`) and grandchild re-parenting (`Child A > Grand` moved to
    //   `Child B > Grand`) are NEVER miscounted as preserving all existing children!
    // - If replacement preserves EVERY existing child (with count and hierarchy intact) ->
    //   expand to `full_section_end_idx` for a clean full-subtree update.
    // - If replacement partially overlaps existing children (by `(level, text_lower, rel_prefix)`) ->
    //   reject with `InvalidArgument` (zero duplication, zero deletion).
    // - If replacement introduces only unrelated headings -> reject if any same-container heading
    //   has `level < first_existing_child.level` (would silently reparent preserved children),
    //   otherwise keep `direct_end_idx` so all existing child subsections stay intact!
    let end_idx = match (opts.mode, opts.include_subsections) {
        (SectionEditMode::Replace, false) if full_section_end_idx > direct_end_idx => {
            let normalized_for_parse: String = if !target.line_prefix.is_empty() {
                let pfx = &target.line_prefix;
                effective_content
                    .lines()
                    .map(|l| l.strip_prefix(pfx.as_str()).unwrap_or(l))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                effective_content.to_string()
            };
            let repl_headings = locate_headings(&normalized_for_parse, 0);
            if repl_headings.iter().any(|h| h.level <= target.level) {
                return Err(VaultError::InvalidArgument(format!(
                    "replacement content for '{}' contains a heading at or above level {} while existing subsections are preserved; pass include_subsections=true or update the note directly",
                    target.text, target.level
                )));
            }
            let existing_children: Vec<&LocatedHeading> = headings[h_idx + 1..]
                .iter()
                .take_while(|h| h.start_line_idx < full_section_end_idx)
                .collect();
            // Compute occurrence-disambiguated structural keys (`child a#1 > grand#1` vs
            // `child a#2 > grand#1`) so moving a grandchild between two identically named sibling
            // headings or omitting a duplicate sibling is NEVER miscounted as preserving the tree!
            let build_structural_ids = |items: &[(u8, String, String)]| -> Vec<(u8, String, String, String)> {
                let mut stack: Vec<(u8, String)> = Vec::new();
                let mut sibling_counts: std::collections::BTreeMap<(String, u8, String), usize> =
                    std::collections::BTreeMap::new();
                let mut ids = Vec::with_capacity(items.len());
                for (level, text_lower, rel_prefix) in items {
                    while let Some((last_level, _)) = stack.last() {
                        if *last_level >= *level {
                            stack.pop();
                        } else {
                            break;
                        }
                    }
                    let parent_id = stack
                        .last()
                        .map(|(_, id)| id.as_str())
                        .unwrap_or("")
                        .to_string();
                    let occ = sibling_counts
                        .entry((parent_id.clone(), *level, text_lower.clone()))
                        .or_insert(0);
                    *occ += 1;
                    let node_id = if parent_id.is_empty() {
                        format!("{text_lower}#{occ}")
                    } else {
                        format!("{parent_id} > {text_lower}#{occ}")
                    };
                    stack.push((*level, node_id.clone()));
                    ids.push((*level, text_lower.clone(), node_id, rel_prefix.clone()));
                }
                ids
            };
            let existing_items: Vec<(u8, String, String)> = existing_children
                .iter()
                .map(|ex| {
                    let ex_rel_prefix = ex
                        .line_prefix
                        .strip_prefix(&target.line_prefix)
                        .unwrap_or(&ex.line_prefix)
                        .to_string();
                    (ex.level, ex.text.to_lowercase(), ex_rel_prefix)
                })
                .collect();
            let repl_items: Vec<(u8, String, String)> = repl_headings
                .iter()
                .map(|rh| (rh.level, rh.text.to_lowercase(), rh.line_prefix.clone()))
                .collect();
            let existing_ids = build_structural_ids(&existing_items);
            let repl_ids = build_structural_ids(&repl_items);
            let existing_loose: std::collections::BTreeSet<(u8, String, String)> =
                existing_items.iter().cloned().collect();
            let any_loose_overlap = repl_items.iter().any(|item| existing_loose.contains(item));
            // Verify every existing child appears in `repl_ids` with the EXACT same occurrence-
            // disambiguated structural path AND in the same document order (subsequence check)!
            let mut repl_cursor = 0usize;
            let mut matched_in_order = 0usize;
            for ex_id in &existing_ids {
                if let Some(pos) = repl_ids[repl_cursor..].iter().position(|r| r == ex_id) {
                    repl_cursor += pos + 1;
                    matched_in_order += 1;
                } else {
                    break;
                }
            }
            let all_preserved_in_hierarchy =
                !existing_children.is_empty() && matched_in_order == existing_ids.len();
            if all_preserved_in_hierarchy {
                full_section_end_idx
            } else if any_loose_overlap {
                return Err(VaultError::InvalidArgument(format!(
                    "replacement content for '{}' partially overlaps or restructures existing subsections while include_subsections=false; pass include_subsections=true to replace the full subtree or omit existing child headings to edit only the intro",
                    target.text
                )));
            } else {
                if let Some(first_child) = existing_children.first()
                    && repl_headings
                        .iter()
                        .any(|rh| rh.line_prefix.is_empty() && rh.level < first_child.level)
                {
                    return Err(VaultError::InvalidArgument(format!(
                        "replacement content for '{}' introduces a heading shallower than existing subsection '{}' (level {}), which would reparent preserved subsections; pass include_subsections=true to restructure the subtree",
                        target.text, first_child.text, first_child.level
                    )));
                }
                direct_end_idx
            }
        }
        (SectionEditMode::Replace, false) => direct_end_idx,
        _ => full_section_end_idx,
    };

    let before_and_heading: String = lines[..=heading_end_idx].concat();
    let existing_section: String = lines[heading_end_idx + 1..end_idx].concat();
    let after: String = lines[end_idx..].concat();

    // Exact no-op check against the direct intro slice too (preserves revision & skips activity!)
    if matches!(opts.mode, SectionEditMode::Replace)
        && effective_content.trim_end_matches(['\r', '\n'])
            == existing_section.trim_end_matches(['\r', '\n'])
    {
        return Ok(raw.to_string());
    }

    let mut heading_part = before_and_heading;
    if !heading_part.ends_with('\n') {
        heading_part.push('\n');
    }

    let updated_section = if !target.line_prefix.is_empty() {
        let prefix = &target.line_prefix;
        let blank_prefix = &target.blank_line_prefix;
        // Format replacement content to stay strictly inside the enclosing container:
        // - Pure-whitespace containers (list items, footnotes: `blank_prefix.is_empty()`):
        //   decide ONCE per block based on actual line prefixes (NEVER assuming indentation just
        //   because a heading was stripped!). If every non-empty line already begins with `prefix`,
        //   keep relative indentation intact; otherwise indent EVERY non-empty line uniformly so
        //   fenced code blocks (Rust/Python/YAML), nested bullets, and unindented bodies after a
        //   stripped heading NEVER escape or lose relative indentation!
        // - Blockquote containers (`!blank_prefix.is_empty()`):
        //   keep lines already carrying the exact `prefix` (preserving mixed read-back + newly added
        //   lines), while never skipping prefixing inside fenced code blocks!
        let format_contained = |s: &str| -> String {
            let trimmed = s.trim_matches('\n');
            if blank_prefix.is_empty() {
                let mut has_non_empty = false;
                let all_prefixed = trimmed.lines().all(|l| {
                    if l.trim().is_empty() {
                        true
                    } else {
                        has_non_empty = true;
                        l.starts_with(prefix)
                    }
                }) && has_non_empty;
                trimmed
                    .lines()
                    .map(|l| {
                        if l.trim().is_empty() {
                            String::new()
                        } else if all_prefixed {
                            l.to_string()
                        } else {
                            format!("{prefix}{l}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                let code_mask = code_block_lines(trimmed);
                trimmed
                    .lines()
                    .enumerate()
                    .map(|(i, l)| {
                        let in_code = code_mask.get(i).copied().unwrap_or(false);
                        if l.trim().is_empty()
                            || (!in_code && l.trim() == blank_prefix)
                        {
                            blank_prefix.clone()
                        } else if !in_code && l.starts_with(prefix) {
                            l.to_string()
                        } else {
                            format!("{prefix}{l}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        };
        let after_trimmed_start = after.trim_start_matches([' ', '\t']);
        let after_continues_outer_quote = after_trimmed_start.starts_with('>');
        let after_starts_ordered_marker = {
            let bytes = after_trimmed_start.as_bytes();
            let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            (1..=9).contains(&digits)
                && bytes.len() >= digits + 2
                && matches!(bytes[digits], b'.' | b')')
                && matches!(bytes[digits + 1], b' ' | b'\t')
        };
        let after_starts_list_marker = after_trimmed_start.starts_with("- ")
            || after_trimmed_start.starts_with("* ")
            || after_trimmed_start.starts_with("+ ")
            || after_starts_ordered_marker;
        let existing_has_trail_blank_quote = !blank_prefix.is_empty()
            && existing_section
                .trim_end_matches(['\r', '\n'])
                .lines()
                .last()
                .is_some_and(|l| l.trim() == blank_prefix.as_str());
        let after_starts_blank_quote = !blank_prefix.is_empty()
            && after
                .lines()
                .next()
                .is_some_and(|l| l.trim() == blank_prefix.as_str());
        let trail: String = if after.is_empty() || after.starts_with('\n') || after.starts_with("\r\n") {
            "\n".to_string()
        } else if !blank_prefix.is_empty()
            && after_continues_outer_quote
            && !after_starts_blank_quote
            && (existing_has_trail_blank_quote || end_idx < full_section_end_idx)
        {
            // Preserve blank blockquote separator line (`>`) before a child heading (especially
            // Setext children like `> QChild\n> ------`) so replacement text never merges into it!
            format!("\n{blank_prefix}\n")
        } else if after_continues_outer_quote
            || (blank_prefix.is_empty() && after_starts_list_marker)
        {
            "\n".to_string()
        } else {
            "\n\n".to_string()
        };
        let para_sep = if blank_prefix.is_empty() {
            "\n\n".to_string()
        } else {
            format!("\n{blank_prefix}\n")
        };
        let append_wants_para =
            effective_content.starts_with("\n\n") || effective_content.starts_with("\r\n\r\n");
        let prepend_wants_para =
            effective_content.ends_with("\n\n") || effective_content.ends_with("\r\n\r\n");
        let existing_has_lead_blank = if blank_prefix.is_empty() {
            existing_section.starts_with('\n')
                || existing_section.starts_with("\r\n")
                || (existing_section.is_empty()
                    && lines
                        .get(heading_end_idx + 1)
                        .is_some_and(|l| l.trim().is_empty()))
        } else {
            existing_section
                .lines()
                .next()
                .is_some_and(|l| l.trim() == blank_prefix.as_str())
        };
        let lead = if existing_has_lead_blank {
            if blank_prefix.is_empty() {
                "\n".to_string()
            } else {
                format!("{blank_prefix}\n")
            }
        } else {
            String::new()
        };
        let empty_quote_sep = || -> String {
            if !blank_prefix.is_empty()
                && after_continues_outer_quote
                && !after_starts_blank_quote
                && (existing_has_lead_blank
                    || existing_has_trail_blank_quote
                    || end_idx < full_section_end_idx)
            {
                format!("{blank_prefix}\n")
            } else {
                String::new()
            }
        };
        match opts.mode {
            SectionEditMode::Replace => {
                if effective_content.trim().is_empty() {
                    empty_quote_sep()
                } else {
                    let mut body_for_contained = effective_content.trim_matches('\n');
                    if !blank_prefix.is_empty() {
                        loop {
                            let first_line = body_for_contained.lines().next().unwrap_or("");
                            if first_line.trim() == blank_prefix.as_str() {
                                if let Some((_, rest)) = body_for_contained.split_once('\n') {
                                    body_for_contained = rest.trim_start_matches('\n');
                                } else {
                                    body_for_contained = "";
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    if body_for_contained.trim().is_empty() {
                        empty_quote_sep()
                    } else {
                        format!("{lead}{}{trail}", format_contained(body_for_contained))
                    }
                }
            }
            SectionEditMode::Append => {
                let mut trimmed_existing = existing_section.trim_end_matches('\n');
                if !blank_prefix.is_empty() {
                    while let Some(prefix_rest) = trimmed_existing.strip_suffix(blank_prefix.as_str())
                        && (prefix_rest.is_empty() || prefix_rest.ends_with('\n'))
                    {
                        trimmed_existing = prefix_rest.trim_end_matches('\n');
                    }
                }
                let contained_new = format_contained(effective_content);
                if trimmed_existing.trim().is_empty() {
                    format!("{lead}{contained_new}{trail}")
                } else {
                    let join = if append_wants_para { &para_sep } else { "\n" };
                    format!("{trimmed_existing}{join}{contained_new}{trail}")
                }
            }
            SectionEditMode::Prepend => {
                // Strip leading AND trailing blank quote lines (`>` / `> >`) from
                // `existing_section` so repeated prepends never pile up blank `>` lines, while
                // `{lead}` and `{trail}` preserve the exact original surrounding separators!
                let mut trimmed_existing = existing_section.trim_matches('\n');
                if !blank_prefix.is_empty() {
                    loop {
                        let first_line = trimmed_existing.lines().next().unwrap_or("");
                        if first_line.trim() == blank_prefix.as_str() {
                            if let Some((_, rest)) = trimmed_existing.split_once('\n') {
                                trimmed_existing = rest.trim_start_matches('\n');
                            } else {
                                trimmed_existing = "";
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    while let Some(prefix_rest) =
                        trimmed_existing.strip_suffix(blank_prefix.as_str())
                        && (prefix_rest.is_empty() || prefix_rest.ends_with('\n'))
                    {
                        trimmed_existing = prefix_rest.trim_end_matches('\n');
                    }
                }
                let contained_new = format_contained(effective_content);
                if trimmed_existing.is_empty() {
                    format!("{lead}{contained_new}{trail}")
                } else {
                    let join = if prepend_wants_para { &para_sep } else { "\n" };
                    format!("{lead}{contained_new}{join}{trimmed_existing}{trail}")
                }
            }
        }
    } else {
        let trailing_sep =
            if after.is_empty() || after.starts_with('\n') || after.starts_with("\r\n") {
                "\n"
            } else {
                "\n\n"
            };
        let append_wants_para =
            effective_content.starts_with("\n\n") || effective_content.starts_with("\r\n\r\n");
        let prepend_wants_para =
            effective_content.ends_with("\n\n") || effective_content.ends_with("\r\n\r\n");
        match opts.mode {
            SectionEditMode::Replace => {
                if effective_content.trim().is_empty() {
                    if after.is_empty() || after.starts_with('\n') || after.starts_with("\r\n") {
                        String::new()
                    } else {
                        "\n".to_string()
                    }
                } else {
                    let trimmed = effective_content.trim_matches('\n');
                    format!("\n{trimmed}{trailing_sep}")
                }
            }
            SectionEditMode::Append => {
                let trimmed_existing = existing_section.trim_end_matches('\n');
                let trimmed_new = effective_content.trim_matches('\n');
                if trimmed_existing.trim().is_empty() {
                    format!("\n{trimmed_new}{trailing_sep}")
                } else {
                    let join = if append_wants_para { "\n\n" } else { "\n" };
                    format!("{trimmed_existing}{join}{trimmed_new}{trailing_sep}")
                }
            }
            SectionEditMode::Prepend => {
                let trimmed_existing = existing_section.trim_matches('\n');
                let trimmed_new = effective_content.trim_matches('\n');
                if trimmed_existing.is_empty() {
                    format!("\n{trimmed_new}{trailing_sep}")
                } else {
                    let join = if prepend_wants_para { "\n\n" } else { "\n" };
                    format!("\n{trimmed_new}{join}{trimmed_existing}{trailing_sep}")
                }
            }
        }
    };

    let new_body = format!("{heading_part}{updated_section}{after}");

    // End-to-end structural integrity post-condition: verify that the edit NEVER leaves an
    // unclosed code fence or HTML block that swallows subsequent content, and NEVER alters or
    // silently reparents headings after the edited range!
    let after_orig_headings: Vec<(u8, String, String)> = headings
        .iter()
        .filter(|h| h.start_line_idx >= end_idx)
        .map(|h| (h.level, h.text.to_lowercase(), h.heading_path.to_lowercase()))
        .collect();
    let prefix_before_after_len = heading_part.len() + updated_section.len();
    let after_start_line_idx = new_body[..prefix_before_after_len]
        .bytes()
        .filter(|&b| b == b'\n')
        .count();
    if !after_orig_headings.is_empty() {
        let new_headings = locate_headings(&new_body, 0);
        let after_new_headings: Vec<(u8, String, String)> = new_headings
            .iter()
            .filter(|h| h.start_line_idx >= after_start_line_idx)
            .map(|h| (h.level, h.text.to_lowercase(), h.heading_path.to_lowercase()))
            .collect();
        let intact = after_new_headings.len() == after_orig_headings.len()
            && after_new_headings.iter().zip(&after_orig_headings).all(|(n, o)| {
                if !opts.include_subsections {
                    n == o
                } else {
                    n.0 == o.0 && n.1 == o.1
                }
            });
        if !intact {
            return Err(VaultError::InvalidArgument(format!(
                "section edit for '{}' leaves an unclosed code fence or alters/reparents subsequent headings; close any open code blocks or pass include_subsections=true to restructure subsections",
                target.text
            )));
        }
    }
    if let Some(rel_non_empty) = after.lines().position(|l| !l.trim().is_empty()) {
        let orig_code = code_block_lines(body);
        let new_code = code_block_lines(&new_body);
        let orig_in_code = orig_code.get(end_idx + rel_non_empty).copied().unwrap_or(false);
        let new_in_code = new_code
            .get(after_start_line_idx + rel_non_empty)
            .copied()
            .unwrap_or(false);
        if !orig_in_code && new_in_code {
            return Err(VaultError::InvalidArgument(format!(
                "section edit for '{}' leaves an unclosed code block that swallows subsequent content",
                target.text
            )));
        }
    }

    Ok(format!("{fm_prefix}{new_body}"))
}

/// Extract a Markdown section by heading name or path (used by `read_note(section)` and `![[note#Heading]]`).
pub fn extract_section(
    path: &str,
    raw: &str,
    heading_query: &str,
    include_subsections: bool,
) -> VaultResult<String> {
    extract_section_with_occurrence(path, raw, heading_query, None, include_subsections)
}

/// Extract a Markdown section by heading name or path with optional 1-based `occurrence` disambiguation.
pub fn extract_section_with_occurrence(
    path: &str,
    raw: &str,
    heading_query: &str,
    occurrence: Option<usize>,
    include_subsections: bool,
) -> VaultResult<String> {
    let (_, body) = split_frontmatter_raw(raw);
    let fm_line_offset = frontmatter_line_count(raw, body);
    let lines: Vec<&str> = body.split_inclusive('\n').collect();
    let headings = locate_headings(body, fm_line_offset);

    let Some(h_idx) = find_matching_heading(path, &headings, heading_query, occurrence)? else {
        let available: Vec<String> = headings.iter().map(|h| h.heading_path.clone()).collect();
        let available_hint = if available.is_empty() {
            " (note has no headings)".to_string()
        } else {
            format!("; available headings: {}", available.join(", "))
        };
        return Err(VaultError::SectionNotFound {
            path: path.to_string(),
            heading: heading_query.to_string(),
            available,
            available_hint,
        });
    };

    let target = &headings[h_idx];
    let container_end = target.container_end_idx;
    let end_idx = if include_subsections {
        headings[h_idx + 1..]
            .iter()
            .find(|next| next.start_line_idx < container_end && next.level <= target.level)
            .map(|next| next.start_line_idx)
            .unwrap_or(container_end)
    } else {
        headings
            .get(h_idx + 1)
            .filter(|next| next.start_line_idx < container_end)
            .map(|next| next.start_line_idx)
            .unwrap_or(container_end)
    };

    Ok(lines[target.start_line_idx..end_idx].concat())
}

/// Resolve a heading query (`"Heading"` or `"Parent > Child"`) in `raw` to its 1-based `body_line`,
/// allowing `bitop-web` to map nested embeds/wikilinks (`![[note#Second > Child]]`) to the exact
/// Comrak anchor ID (e.g. `#h-child-1`) when duplicate leaf headings exist.
pub fn resolve_heading_body_line(path: &str, raw: &str, heading_query: &str) -> Option<usize> {
    let (_, body) = split_frontmatter_raw(raw);
    let fm_line_offset = frontmatter_line_count(raw, body);
    let headings = locate_headings(body, fm_line_offset);
    find_matching_heading(path, &headings, heading_query, None)
        .ok()
        .flatten()
        .map(|idx| headings[idx].body_line)
}

/// Rename a heading inside a Markdown note (supports both ATX and Setext headings).
/// Returns `(updated_markdown, old_heading_text, matched_same_text_occurrence, total_same_text_before, new_prior_same_slug_count, new_total_same_slug_before)`.
pub fn rename_heading_in_markdown(
    path: &str,
    raw: &str,
    heading_query: &str,
    new_heading: &str,
    occurrence: Option<usize>,
) -> VaultResult<(String, String, usize, usize, usize, usize)> {
    let clean_new = new_heading.trim().trim_start_matches('#').trim();
    if clean_new.is_empty() {
        return Err(VaultError::InvalidArgument(
            "new_heading cannot be empty".into(),
        ));
    }
    let (_, body) = split_frontmatter_raw(raw);
    let prefix_len = raw.len() - body.len();
    let fm_prefix = &raw[..prefix_len];
    let fm_line_offset = frontmatter_line_count(raw, body);

    let mut lines: Vec<String> = body.split_inclusive('\n').map(String::from).collect();
    let headings = locate_headings(body, fm_line_offset);

    let Some(h_idx) = find_matching_heading(path, &headings, heading_query, occurrence)? else {
        let available: Vec<String> = headings.iter().map(|h| h.heading_path.clone()).collect();
        let available_hint = if available.is_empty() {
            " (note has no headings)".to_string()
        } else {
            format!("; available headings: {}", available.join(", "))
        };
        return Err(VaultError::SectionNotFound {
            path: path.to_string(),
            heading: heading_query.to_string(),
            available,
            available_hint,
        });
    };

    let target = &headings[h_idx];
    let old_text = target.text.clone();
    let same_text_occurrence = headings[..=h_idx]
        .iter()
        .filter(|h| h.text.trim().eq_ignore_ascii_case(old_text.trim()))
        .count();
    let total_same_before = headings
        .iter()
        .filter(|h| h.text.trim().eq_ignore_ascii_case(old_text.trim()))
        .count();
    let new_slug = slugify_heading_fragment(clean_new);
    let new_prior_same_slug_count = if new_slug.is_empty() {
        0
    } else {
        headings[..h_idx]
            .iter()
            .filter(|h| slugify_heading_fragment(&h.text) == new_slug)
            .count()
    };
    let new_total_same_slug_before = if new_slug.is_empty() {
        0
    } else {
        headings
            .iter()
            .enumerate()
            .filter(|(idx, h)| *idx != h_idx && slugify_heading_fragment(&h.text) == new_slug)
            .count()
    };
    let orig_line = &lines[target.start_line_idx];
    let eol = if orig_line.ends_with("\r\n") {
        "\r\n"
    } else if orig_line.ends_with('\n') {
        "\n"
    } else {
        ""
    };

    if target.heading_end_idx == target.start_line_idx {
        // ATX heading (preserve any leading blockquote/list container prefix like `> `)
        let line_no_eol = &orig_line[..orig_line.len() - eol.len()];
        let prefix = match line_no_eol.find('#') {
            Some(pos) => &line_no_eol[..pos],
            None => "",
        };
        let hashes = "#".repeat(target.level as usize);
        lines[target.start_line_idx] = format!("{prefix}{hashes} {clean_new}{eol}");
    } else {
        // Setext heading (including multiline Setext headings): replace the first heading line
        // preserving any container prefix, clear any extra text lines before the underline,
        // and keep the underline on `heading_end_idx`.
        let line_no_eol = &orig_line[..orig_line.len() - eol.len()];
        let after_bq = strip_blockquote_prefixes(line_no_eol);
        let bq_prefix = &line_no_eol[..line_no_eol.len() - after_bq.len()];
        lines[target.start_line_idx] = format!("{bq_prefix}{clean_new}{eol}");
        for extra_line in lines
            .iter_mut()
            .take(target.heading_end_idx)
            .skip(target.start_line_idx + 1)
        {
            extra_line.clear();
        }
    }

    Ok((
        format!("{fm_prefix}{}", lines.concat()),
        old_text,
        same_text_occurrence,
        total_same_before,
        new_prior_same_slug_count,
        new_total_same_slug_before,
    ))
}

/// Apply a transformation function to non-code segments of Markdown body (skipping YAML frontmatter,
/// fenced code blocks, and inline code spans).
fn transform_body_outside_code<F>(raw: &str, mut transform_segment: F) -> String
where
    F: FnMut(&str) -> String,
{
    let (_, body) = split_frontmatter_raw(raw);
    let prefix_len = raw.len() - body.len();
    let mut out = String::with_capacity(raw.len() + 32);
    out.push_str(&raw[..prefix_len]);

    let code_lines = code_block_lines(body);

    for (line_idx, line) in body.split_inclusive('\n').enumerate() {
        if code_lines.get(line_idx).copied().unwrap_or(false) {
            out.push_str(line);
            continue;
        }

        // Split line around inline code spans so we never touch `` `[[...]]` ``.
        let mut last = 0usize;
        for m in INLINE_CODE_RE.find_iter(line) {
            if m.start() > last {
                out.push_str(&transform_segment(&line[last..m.start()]));
            }
            out.push_str(m.as_str());
            last = m.end();
        }
        if last < line.len() {
            out.push_str(&transform_segment(&line[last..]));
        }
    }

    out
}

/// Rewrite incoming `[[wikilinks]]` AND relative Markdown `[label](path.md#Heading)` links
/// when a note is moved/renamed/archived, using canonical vault target resolution.
///
/// - Skips YAML frontmatter, fenced code blocks, and inline code spans.
/// - Only touches links that actually resolved to `old_path` before the move.
/// - Leaves `[[wikilinks]]` untouched if they STILL unambiguously resolve to `new_path`
///   (e.g. frontmatter aliases or unique filenames/titles) so readable links are never uglified into paths.
/// - Rewrites relative Markdown links (`[text](old.md#Sec "title")`, including percent-encoded paths)
///   to the updated relative path from `source_path` to `new_path`, preserving fragments and titles.
pub fn rewrite_links_for_move(
    raw: &str,
    source_path: &str,
    old_path: &str,
    new_path: &str,
    pre_move_lookup: &HashMap<String, String>,
    post_move_lookup: &HashMap<String, String>,
) -> (String, usize) {
    let new_no_ext = strip_md_ext(new_path);
    let mut count = 0usize;
    let mut pending_ref_continuation = false;

    let updated = transform_body_outside_code(raw, |seg| {
        if pending_ref_continuation {
            pending_ref_continuation = false;
            if let Some(rebuilt) = rewrite_multiline_ref_continuation(seg, |rest| {
                rewrite_md_dest_for_incoming_move(rest, source_path, old_path, new_path)
            }) {
                count += 1;
                return rebuilt;
            }
        }

        // 1. Canonical wikilink rewriting
        let after_wiki = WIKILINK_RE
            .replace_all(seg, |caps: &regex::Captures| {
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
                if target.is_empty() {
                    return full.to_string();
                }

                // Must actually resolve to `old_path` before the move
                if resolve_wikilink_target(pre_move_lookup, target) != Some(old_path) {
                    return full.to_string();
                }

                // If the link STILL unambiguously resolves to `new_path` (e.g. alias or unique title/stem),
                // keep the original clean link text intact!
                if resolve_wikilink_target(post_move_lookup, target) == Some(new_path) {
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
            })
            .into_owned();

        // 2. Relative Markdown inline link rewriting (`[label](target.md#Heading "title")`)
        let after_inline = MD_LINK_RE
            .replace_all(&after_wiki, |caps: &regex::Captures| {
                let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
                if full.starts_with('!') {
                    return full.to_string();
                }
                let label = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let raw_inside = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                if let Some(rebuilt_inside) =
                    rewrite_md_dest_for_incoming_move(raw_inside, source_path, old_path, new_path)
                {
                    count += 1;
                    format!("[{label}]({rebuilt_inside})")
                } else {
                    full.to_string()
                }
            })
            .into_owned();

        // 3. Relative Markdown reference link definition rewriting (`[ref]: target.md#Heading "title"`, `[ref]:target.md`, or 2-line `[ref]:\n  target.md`)
        if let Some(caps) = MD_REF_DEF_RE.captures(&after_inline) {
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let ref_label = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            let raw_rest = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let eol = caps.get(4).map(|m| m.as_str()).unwrap_or("");
            if !ref_label.starts_with('^') {
                if raw_rest.trim().is_empty() {
                    pending_ref_continuation = true;
                } else if is_valid_ref_def_rest(raw_rest)
                    && let Some(rebuilt_rest) =
                        rewrite_md_dest_for_incoming_move(raw_rest, source_path, old_path, new_path)
                {
                    count += 1;
                    return format!("{prefix}{rebuilt_rest}{eol}");
                }
            }
        }
        after_inline
    });

    (updated, count)
}

fn rewrite_md_dest_for_incoming_move(
    raw_inside: &str,
    source_path: &str,
    old_path: &str,
    new_path: &str,
) -> Option<String> {
    let (leading_ws, angle, dest_raw, trailing) = split_md_link_parts(raw_inside)?;
    if dest_raw.is_empty()
        || dest_raw.starts_with('#')
        || dest_raw.starts_with('&')
        || has_uri_scheme(dest_raw)
    {
        return None;
    }
    let (path_raw, frag_raw) = match dest_raw.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (dest_raw, None),
    };
    let decoded_path = percent_decode_str(path_raw).decode_utf8_lossy();
    let decoded_trimmed = decoded_path.trim();
    if decoded_trimmed.is_empty()
        || !(decoded_trimmed.ends_with(".md")
            || decoded_trimmed.ends_with(".MD")
            || !decoded_trimmed.contains('.'))
    {
        return None;
    }
    let resolved_rel = resolve_relative_md_target_strict(source_path, decoded_trimmed)?;
    let targets_old = resolved_rel.eq_ignore_ascii_case(old_path)
        || strip_md_ext(&resolved_rel).eq_ignore_ascii_case(strip_md_ext(old_path));
    if !targets_old {
        return None;
    }

    let mut new_rel = relative_path_between(source_path, new_path);
    if decoded_trimmed.starts_with("./") && !new_rel.starts_with("../") {
        new_rel = format!("./{new_rel}");
    }
    if decoded_trimmed.starts_with('/') {
        new_rel = format!("/{new_path}");
    }
    let encoded_path = if angle {
        new_rel
    } else {
        encode_md_path_segment(&new_rel)
    };
    let mut new_dest = encoded_path;
    if let Some(frag) = frag_raw {
        new_dest.push('#');
        new_dest.push_str(frag);
    }
    if new_dest == dest_raw {
        return None;
    }
    if angle {
        Some(format!("{leading_ws}<{new_dest}>{trailing}"))
    } else {
        Some(format!("{leading_ws}{new_dest}{trailing}"))
    }
}

/// Rewrite OUTGOING relative Markdown links (both inline AND reference-style `[ref]: ...`)
/// INSIDE a note that just moved across folders (`old_path` -> `new_path`).
pub fn rewrite_outgoing_relative_md_links_for_move(
    raw: &str,
    old_path: &str,
    new_path: &str,
    pre_move_exact_lookup: &HashMap<String, String>,
) -> (String, usize) {
    let mut count = 0usize;
    let mut pending_ref_continuation = false;

    let updated = transform_body_outside_code(raw, |seg| {
        if pending_ref_continuation {
            pending_ref_continuation = false;
            if let Some(rebuilt) = rewrite_multiline_ref_continuation(seg, |rest| {
                rewrite_md_dest_for_outgoing_move(rest, old_path, new_path, pre_move_exact_lookup)
            }) {
                count += 1;
                return rebuilt;
            }
        }

        let after_inline = MD_LINK_RE
            .replace_all(seg, |caps: &regex::Captures| {
                let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
                if full.starts_with('!') {
                    return full.to_string();
                }
                let label = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let raw_inside = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                if let Some(rebuilt_inside) = rewrite_md_dest_for_outgoing_move(
                    raw_inside,
                    old_path,
                    new_path,
                    pre_move_exact_lookup,
                ) {
                    count += 1;
                    format!("[{label}]({rebuilt_inside})")
                } else {
                    full.to_string()
                }
            })
            .into_owned();

        if let Some(caps) = MD_REF_DEF_RE.captures(&after_inline) {
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let ref_label = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            let raw_rest = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let eol = caps.get(4).map(|m| m.as_str()).unwrap_or("");
            if !ref_label.starts_with('^') {
                if raw_rest.trim().is_empty() {
                    pending_ref_continuation = true;
                } else if is_valid_ref_def_rest(raw_rest)
                    && let Some(rebuilt_rest) = rewrite_md_dest_for_outgoing_move(
                        raw_rest,
                        old_path,
                        new_path,
                        pre_move_exact_lookup,
                    )
                {
                    count += 1;
                    return format!("{prefix}{rebuilt_rest}{eol}");
                }
            }
        }
        after_inline
    });

    (updated, count)
}

fn rewrite_md_dest_for_outgoing_move(
    raw_inside: &str,
    old_path: &str,
    new_path: &str,
    pre_move_exact_lookup: &HashMap<String, String>,
) -> Option<String> {
    let (leading_ws, angle, dest_raw, trailing) = split_md_link_parts(raw_inside)?;
    if dest_raw.is_empty()
        || dest_raw.starts_with('#')
        || dest_raw.starts_with('/')
        || dest_raw.starts_with('&')
        || has_uri_scheme(dest_raw)
    {
        return None;
    }
    let (path_raw, frag_raw) = match dest_raw.split_once('#') {
        Some((p, f)) => (p, Some(f)),
        None => (dest_raw, None),
    };
    let decoded_path = percent_decode_str(path_raw).decode_utf8_lossy();
    let decoded_trimmed = decoded_path.trim();
    if decoded_trimmed.is_empty()
        || !(decoded_trimmed.ends_with(".md")
            || decoded_trimmed.ends_with(".MD")
            || !decoded_trimmed.contains('.'))
    {
        return None;
    }
    let resolved_old = resolve_relative_md_target_strict(old_path, decoded_trimmed)?;
    let target_note_path = resolve_wikilink_target(pre_move_exact_lookup, &resolved_old)?;
    let effective_target = if target_note_path == old_path {
        new_path
    } else {
        target_note_path
    };

    let mut new_rel = relative_path_between(new_path, effective_target);
    if decoded_trimmed.starts_with("./") && !new_rel.starts_with("../") {
        new_rel = format!("./{new_rel}");
    }
    let encoded_path = if angle {
        new_rel
    } else {
        encode_md_path_segment(&new_rel)
    };
    let mut new_dest = encoded_path;
    if let Some(frag) = frag_raw {
        new_dest.push('#');
        new_dest.push_str(frag);
    }
    if new_dest == dest_raw {
        return None;
    }
    if angle {
        Some(format!("{leading_ws}<{new_dest}>{trailing}"))
    } else {
        Some(format!("{leading_ws}{new_dest}{trailing}"))
    }
}

/// Rewrite `[[target#Old Heading]]` wikilinks, inline `[label](target.md#Old%20Heading)` links,
/// AND reference definitions `[ref]: target.md#Old%20Heading` when a heading is renamed:
/// - Uses canonical vault target resolution so an alias colliding with another note's filename
///   NEVER corrupts links to that unrelated note.
/// - Respects `heading_occurrence` and `total_same_before`: renaming occurrence 2 of 3 rewrites
///   `#repeat-1` -> `#new-heading` AND shifts occurrence 3's `#repeat-2` -> `#repeat-1` while
///   leaving occurrence 1's `[[#Repeat]]` / `#repeat` intact!
#[allow(clippy::too_many_arguments)]
pub fn rewrite_heading_links_canonical(
    raw: &str,
    source_path: &str,
    target_path: &str,
    old_heading: &str,
    new_heading: &str,
    heading_occurrence: usize,
    total_same_before: usize,
    new_prior_same_slug_count: usize,
    new_total_same_slug_before: usize,
    canonical_lookup: &HashMap<String, String>,
) -> (String, usize) {
    let old_clean = old_heading.trim();
    let new_clean = new_heading.trim();
    let occ = heading_occurrence.max(1);
    let total_same = total_same_before.max(occ);
    let mut count = 0usize;
    let mut pending_ref_continuation = false;

    let updated = transform_body_outside_code(raw, |seg| {
        if pending_ref_continuation {
            pending_ref_continuation = false;
            if let Some(rebuilt) = rewrite_multiline_ref_continuation(seg, |rest| {
                rewrite_md_dest_for_heading_rename(
                    rest,
                    source_path,
                    target_path,
                    old_clean,
                    new_clean,
                    occ,
                    total_same,
                    new_prior_same_slug_count,
                    new_total_same_slug_before,
                )
            }) {
                count += 1;
                return rebuilt;
            }
        }

        // 1. Canonical wikilink heading rewriting (including same-note `[[#Old Heading]]`)
        let after_wiki = if occ == 1 {
            WIKILINK_RE
                .replace_all(seg, |caps: &regex::Captures| {
                    let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
                    let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                    let is_embed = full.starts_with('!');

                    let (target_and_heading, alias) = match inner.split_once('|') {
                        Some((th, a)) => (th, Some(a)),
                        None => (inner, None),
                    };
                    let Some((target, heading)) = target_and_heading.split_once('#') else {
                        return full.to_string();
                    };
                    let target_trimmed = target.trim();
                    let target_matches = if target_trimmed.is_empty() {
                        source_path == target_path
                    } else {
                        resolve_wikilink_target(canonical_lookup, target_trimmed)
                            == Some(target_path)
                    };
                    if !target_matches || !heading.trim().eq_ignore_ascii_case(old_clean) {
                        return full.to_string();
                    }

                    count += 1;
                    let mut rebuilt = String::new();
                    if is_embed {
                        rebuilt.push('!');
                    }
                    rebuilt.push_str("[[");
                    rebuilt.push_str(target_trimmed);
                    rebuilt.push('#');
                    rebuilt.push_str(new_clean);
                    if let Some(a) = alias {
                        rebuilt.push('|');
                        rebuilt.push_str(a);
                    }
                    rebuilt.push_str("]]");
                    rebuilt
                })
                .into_owned()
        } else {
            seg.to_string()
        };

        // 2. Canonical inline Markdown link heading rewriting (`[label](target.md#Old%20Heading "title")` & `[jump](#Old%20Heading)`)
        let after_inline = MD_LINK_RE
            .replace_all(&after_wiki, |caps: &regex::Captures| {
                let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
                if full.starts_with('!') {
                    return full.to_string();
                }
                let label = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let raw_inside = caps.get(2).map(|m| m.as_str()).unwrap_or("");
                if let Some(rebuilt_inside) = rewrite_md_dest_for_heading_rename(
                    raw_inside,
                    source_path,
                    target_path,
                    old_clean,
                    new_clean,
                    occ,
                    total_same,
                    new_prior_same_slug_count,
                    new_total_same_slug_before,
                ) {
                    count += 1;
                    format!("[{label}]({rebuilt_inside})")
                } else {
                    full.to_string()
                }
            })
            .into_owned();

        // 3. Canonical Markdown reference definition heading rewriting (`[ref]: target.md#Old%20Heading "title"`)
        if let Some(caps) = MD_REF_DEF_RE.captures(&after_inline) {
            let prefix = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let ref_label = caps.get(2).map(|m| m.as_str().trim()).unwrap_or("");
            let raw_rest = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let eol = caps.get(4).map(|m| m.as_str()).unwrap_or("");
            if !ref_label.starts_with('^') {
                if raw_rest.trim().is_empty() {
                    pending_ref_continuation = true;
                } else if is_valid_ref_def_rest(raw_rest)
                    && let Some(rebuilt_rest) = rewrite_md_dest_for_heading_rename(
                        raw_rest,
                        source_path,
                        target_path,
                        old_clean,
                        new_clean,
                        occ,
                        total_same,
                        new_prior_same_slug_count,
                        new_total_same_slug_before,
                    )
                {
                    count += 1;
                    return format!("{prefix}{rebuilt_rest}{eol}");
                }
            }
        }
        after_inline
    });

    (updated, count)
}

#[allow(clippy::too_many_arguments)]
fn rewrite_md_dest_for_heading_rename(
    raw_inside: &str,
    source_path: &str,
    target_path: &str,
    old_clean: &str,
    new_clean: &str,
    occ: usize,
    total_same: usize,
    new_prior_same_slug_count: usize,
    new_total_same_slug_before: usize,
) -> Option<String> {
    let (leading_ws, angle, dest_raw, trailing) = split_md_link_parts(raw_inside)?;
    let (path_raw, frag_raw) = dest_raw.split_once('#')?;
    if frag_raw.trim().is_empty() {
        return None;
    }
    let target_matches = if path_raw.is_empty() {
        source_path == target_path
    } else {
        if dest_raw.starts_with('&') || has_uri_scheme(dest_raw) {
            return None;
        }
        let decoded_path = percent_decode_str(path_raw).decode_utf8_lossy();
        let decoded_trimmed = decoded_path.trim();
        if decoded_trimmed.is_empty()
            || !(decoded_trimmed.ends_with(".md")
                || decoded_trimmed.ends_with(".MD")
                || !decoded_trimmed.contains('.'))
        {
            return None;
        }
        let resolved_rel = resolve_relative_md_target_strict(source_path, decoded_trimmed)?;
        resolved_rel.eq_ignore_ascii_case(target_path)
            || strip_md_ext(&resolved_rel).eq_ignore_ascii_case(strip_md_ext(target_path))
    };

    if !target_matches {
        return None;
    }

    let new_frag = rewrite_heading_fragment_for_rename(
        frag_raw,
        old_clean,
        new_clean,
        occ,
        total_same,
        new_prior_same_slug_count,
        new_total_same_slug_before,
    )?;
    let new_dest = format!("{path_raw}#{new_frag}");
    if angle {
        Some(format!("{leading_ws}<{new_dest}>{trailing}"))
    } else {
        Some(format!("{leading_ws}{new_dest}{trailing}"))
    }
}

/// Compute the updated Markdown fragment for a renamed heading occurrence `occ` out of `total_same`:
/// 1. Links matching the renamed `old_clean` occurrence `occ` rewrite to `new_clean` (with
///    `-{new_prior_same_slug_count}` if another heading with the same new slug precedes it).
/// 2. Links matching any later duplicate `old_clean` occurrence `k` (`occ < k <= total_same`)
///    shift DOWN by 1 (`#h-repeat-2` -> `#h-repeat-1`, or `#h-repeat-1` -> `#h-repeat`).
/// 3. Links matching any pre-existing `new_clean` occurrence `m` BELOW the renamed heading
///    (`new_prior_same_slug_count < m <= new_total_same_slug_before`) shift UP by 1
///    (`#h-renamed` -> `#h-renamed-1`, `#h-renamed-1` -> `#h-renamed-2`) so they keep opening
///    their original later section instead of jumping to the newly renamed earlier heading!
fn rewrite_heading_fragment_for_rename(
    raw_frag: &str,
    old_clean: &str,
    new_clean: &str,
    occ: usize,
    total_same: usize,
    new_prior_same_slug_count: usize,
    new_total_same_slug_before: usize,
) -> Option<String> {
    if heading_fragment_matches_occ(raw_frag, old_clean, occ) {
        return Some(encode_md_fragment_like_with_dup(
            new_clean,
            raw_frag,
            new_prior_same_slug_count,
        ));
    }

    let trimmed = raw_frag.trim();
    let decoded = percent_decode_str(trimmed).decode_utf8_lossy();
    let dec = decoded.trim();

    let old_slug = slugify_heading_fragment(old_clean);
    if !old_slug.is_empty() && total_same > occ {
        for k in (occ + 1)..=total_same {
            if heading_fragment_matches_occ(raw_frag, old_clean, k) {
                let expected_dup_slug = format!("{old_slug}-{}", k - 1);
                let has_h_prefix = !dec.eq_ignore_ascii_case(&expected_dup_slug)
                    && (trimmed.starts_with("h-") || trimmed.starts_with("H-"));
                let new_suffix_idx = k - 2;
                let base = if new_suffix_idx == 0 {
                    old_slug.clone()
                } else {
                    format!("{old_slug}-{new_suffix_idx}")
                };
                return Some(if has_h_prefix {
                    format!("h-{base}")
                } else {
                    base
                });
            }
        }
    }

    // Shift UP pre-existing links to headings sharing `new_clean`'s slug that sit BELOW the renamed heading
    let new_slug = slugify_heading_fragment(new_clean);
    if !new_slug.is_empty()
        && new_slug != old_slug
        && new_total_same_slug_before > new_prior_same_slug_count
    {
        for m in (new_prior_same_slug_count + 1)..=new_total_same_slug_before {
            if heading_fragment_matches_occ(raw_frag, new_clean, m) {
                let expected_old_slug = if m == 1 {
                    new_slug.clone()
                } else {
                    format!("{new_slug}-{}", m - 1)
                };
                let has_h_prefix = !dec.eq_ignore_ascii_case(&expected_old_slug)
                    && (trimmed.starts_with("h-") || trimmed.starts_with("H-"));
                let shifted = format!("{new_slug}-{m}");
                return Some(if has_h_prefix {
                    format!("h-{shifted}")
                } else {
                    shifted
                });
            }
        }
    }

    None
}

/// Rewrite `[[wikilinks]]` pointing to `old_path` (including title/aliases) so they point to `new_path`,
/// safely skipping YAML frontmatter, fenced code blocks, and inline code spans.
pub fn rewrite_wikilinks(raw: &str, old_path: &str, new_path: &str) -> (String, usize) {
    rewrite_wikilinks_with_aliases(raw, old_path, new_path, &[])
}

pub fn rewrite_wikilinks_with_aliases(
    raw: &str,
    old_path: &str,
    new_path: &str,
    extra_targets: &[String],
) -> (String, usize) {
    let old_no_ext = strip_md_ext(old_path);
    let old_stem = Path::new(old_no_ext)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(old_no_ext);
    let new_no_ext = strip_md_ext(new_path);

    let mut count = 0usize;
    let updated = transform_body_outside_code(raw, |seg| {
        WIKILINK_RE
            .replace_all(seg, |caps: &regex::Captures| {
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
                    || target_no_ext.eq_ignore_ascii_case(old_stem)
                    || extra_targets
                        .iter()
                        .any(|et| !et.is_empty() && target_no_ext.eq_ignore_ascii_case(et.trim()));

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
            })
            .into_owned()
    });

    (updated, count)
}

/// Rewrite `[[target#Old Heading]]` wikilinks when a heading is renamed (matches path, stem, title, and aliases).
pub fn rewrite_heading_links(
    raw: &str,
    target_path: &str,
    old_heading: &str,
    new_heading: &str,
) -> (String, usize) {
    rewrite_heading_links_with_aliases(raw, target_path, &[], old_heading, new_heading)
}

pub fn rewrite_heading_links_with_aliases(
    raw: &str,
    target_path: &str,
    extra_targets: &[String],
    old_heading: &str,
    new_heading: &str,
) -> (String, usize) {
    let target_no_ext = strip_md_ext(target_path);
    let target_stem = Path::new(target_no_ext)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(target_no_ext);

    let mut count = 0usize;
    let updated = transform_body_outside_code(raw, |seg| {
        WIKILINK_RE
            .replace_all(seg, |caps: &regex::Captures| {
                let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
                let inner = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let is_embed = full.starts_with('!');

                let (target_and_heading, alias) = match inner.split_once('|') {
                    Some((th, a)) => (th, Some(a)),
                    None => (inner, None),
                };
                let Some((target, heading)) = target_and_heading.split_once('#') else {
                    return full.to_string();
                };
                let target_trimmed = target.trim();
                let target_clean = strip_md_ext(target_trimmed);
                let path_matches = target_clean.eq_ignore_ascii_case(target_no_ext)
                    || target_clean.eq_ignore_ascii_case(target_stem)
                    || extra_targets
                        .iter()
                        .any(|et| !et.is_empty() && target_clean.eq_ignore_ascii_case(et.trim()));
                if !path_matches || !heading.trim().eq_ignore_ascii_case(old_heading.trim()) {
                    return full.to_string();
                }

                count += 1;
                let mut rebuilt = String::new();
                if is_embed {
                    rebuilt.push('!');
                }
                rebuilt.push_str("[[");
                rebuilt.push_str(target_trimmed);
                rebuilt.push('#');
                rebuilt.push_str(new_heading.trim());
                if let Some(a) = alias {
                    rebuilt.push('|');
                    rebuilt.push_str(a);
                }
                rebuilt.push_str("]]");
                rebuilt
            })
            .into_owned()
    });

    (updated, count)
}

/// Find a case-insensitive whole-word mention of any needle in Markdown prose
/// (skipping YAML frontmatter, fenced code blocks, inline code, `[[wikilinks]]`, and `[md](links)`).
/// Returns a readable snippet with `«matched»` highlighting if found.
pub fn find_prose_mention(raw: &str, needles: &[String]) -> Option<String> {
    let valid_needles: Vec<String> = needles
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 3)
        .collect();
    if valid_needles.is_empty() {
        return None;
    }

    let (_, body) = split_frontmatter_raw(raw);
    let code_lines = code_block_lines(body);

    for (line_idx, line) in body.lines().enumerate() {
        if code_lines.get(line_idx).copied().unwrap_or(false) {
            continue;
        }

        // Mask out inline code, wikilinks, and markdown links with spaces so positions remain clean.
        let masked = mask_regex_matches(line, &INLINE_CODE_RE);
        let masked = mask_regex_matches(&masked, &WIKILINK_RE);
        let masked = mask_regex_matches(&masked, &MD_LINK_RE);
        let lower_masked = masked.to_lowercase();

        for needle in &valid_needles {
            let needle_lower = needle.to_lowercase();
            let mut search_from = 0usize;
            while let Some(rel_pos) = lower_masked[search_from..].find(&needle_lower) {
                let start = search_from + rel_pos;
                let end = start + needle_lower.len();
                let left_ok = start == 0
                    || !lower_masked[..start]
                        .chars()
                        .next_back()
                        .is_some_and(is_word_char);
                let right_ok = end >= lower_masked.len()
                    || !lower_masked[end..]
                        .chars()
                        .next()
                        .is_some_and(is_word_char);
                if left_ok && right_ok {
                    // Build a clean snippet from the original line around the match.
                    let snippet_start = floor_char_boundary(line, start.saturating_sub(45));
                    let snippet_end = ceil_char_boundary(line, (end + 55).min(line.len()));
                    let prefix = if snippet_start > 0 { "…" } else { "" };
                    let suffix = if snippet_end < line.len() { "…" } else { "" };
                    let safe_start = floor_char_boundary(line, start.min(line.len()));
                    let safe_end = ceil_char_boundary(line, end.min(line.len()));
                    let snippet = format!(
                        "{prefix}{}«{}»{}{suffix}",
                        line[snippet_start..safe_start].trim_start(),
                        &line[safe_start..safe_end],
                        line[safe_end..snippet_end].trim_end(),
                    );
                    return Some(snippet);
                }
                search_from = start + needle_lower.len().max(1);
            }
        }
    }
    None
}

fn mask_regex_matches(input: &str, re: &Regex) -> String {
    re.replace_all(input, |caps: &regex::Captures| {
        let len = caps.get(0).map(|m| m.as_str().len()).unwrap_or(0);
        " ".repeat(len)
    })
    .into_owned()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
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
        is_markdown: false,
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

fn extract_frontmatter_aliases(frontmatter: &Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["aliases", "alias"] {
        let Some(val) = frontmatter.get(key) else {
            continue;
        };
        match val {
            Value::String(s) => {
                for part in s.split(',') {
                    let t = part.trim();
                    if !t.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(t)) {
                        out.push(t.to_string());
                    }
                }
            }
            Value::Array(arr) => {
                for item in arr {
                    if let Value::String(s) = item {
                        let t = s.trim();
                        if !t.is_empty() && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(t)) {
                            out.push(t.to_string());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn extract_frontmatter_starred(frontmatter: &Map<String, Value>) -> bool {
    for key in ["starred", "pinned"] {
        if let Some(val) = frontmatter.get(key) {
            match val {
                Value::Bool(b) if *b => return true,
                Value::String(s) if s.eq_ignore_ascii_case("true") => return true,
                _ => {}
            }
        }
    }
    false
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
    let no_ext = strip_md_ext(path);
    Path::new(no_ext)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(no_ext)
        .to_string()
}

/// Extract the destination portion of a Markdown link `(dest "optional title")` or `(<dest>)`.
fn extract_markdown_link_dest(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('<')
        && let Some((inner, _)) = rest.split_once('>')
    {
        return inner.trim();
    }
    trimmed.split_whitespace().next().unwrap_or("")
}

/// Detect ANY URI scheme (`http:`, `https:`, `javascript:`, `data:`, `mailto:`, `obsidian:`, `ftp:`, etc.).
fn has_uri_scheme(dest: &str) -> bool {
    let prefix = dest.split(['/', '?', '#']).next().unwrap_or("");
    if let Some((scheme, _)) = prefix.split_once(':') {
        !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    } else {
        false
    }
}

/// Split the inside of `(...)` in a Markdown link into `(leading_ws, angle_bracketed, dest, trailing_suffix)`.
fn split_md_link_parts(raw: &str) -> Option<(&str, bool, &str, &str)> {
    let trimmed_start = raw.trim_start();
    let leading_ws = &raw[..raw.len() - trimmed_start.len()];
    if let Some(after_lt) = trimmed_start.strip_prefix('<') {
        let close_idx = after_lt.find('>')?;
        let dest = after_lt[..close_idx].trim();
        let trailing = &after_lt[close_idx + 1..];
        return Some((leading_ws, true, dest, trailing));
    }
    let end_dest = trimmed_start
        .find(|c: char| c.is_whitespace())
        .unwrap_or(trimmed_start.len());
    let dest = &trimmed_start[..end_dest];
    let trailing = &trimmed_start[end_dest..];
    Some((leading_ws, false, dest, trailing))
}

/// Compute a clean POSIX relative path from `source_note_path`'s parent directory to `target_note_path`.
pub fn relative_path_between(source_note_path: &str, target_note_path: &str) -> String {
    let src_parent = Path::new(source_note_path)
        .parent()
        .unwrap_or(Path::new(""));
    let src_parts: Vec<&str> = src_parent
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let dst_parts: Vec<&str> = Path::new(target_note_path)
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();

    let mut common = 0usize;
    while common < src_parts.len()
        && common < dst_parts.len()
        && src_parts[common] == dst_parts[common]
    {
        common += 1;
    }

    let mut out = vec![".."; src_parts.len() - common];
    for part in &dst_parts[common..] {
        out.push(part);
    }
    out.join("/")
}

fn encode_md_path_segment(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for ch in path.chars() {
        match ch {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            other => out.push(other),
        }
    }
    out
}

fn slugify_heading_fragment(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

/// Compute a 0-based line mask marking every line that belongs to a CommonMark `CodeBlock`
/// (fenced or indented, at any blockquote/list/footnote nesting depth) using Comrak's exact AST.
/// Guarantees 100% parity between `bitop-core` indexing/rewriting and `bitop-web` HTML rendering!
fn code_block_lines(body: &str) -> Vec<bool> {
    let line_count = body.lines().count();
    let mut is_code = vec![false; line_count];
    if line_count == 0 {
        return is_code;
    }
    let arena = comrak::Arena::new();
    let opts = comrak_core_options();
    let root = comrak::parse_document(&arena, body, &opts);
    for desc in root.descendants() {
        let data = desc.data.borrow();
        if matches!(data.value, comrak::nodes::NodeValue::CodeBlock(_)) {
            let start = data.sourcepos.start.line;
            let end = data.sourcepos.end.line;
            if start >= 1 && end >= start {
                for slot in is_code.iter_mut().take(end.min(line_count)).skip(start - 1) {
                    *slot = true;
                }
            }
        }
    }
    is_code
}

fn strip_blockquote_prefixes_with_depth(line: &str) -> (&str, usize) {
    let mut s = line;
    let mut depth = 0usize;
    loop {
        let trimmed = s.trim_start_matches(' ');
        if let Some(after) = trimmed.strip_prefix('>') {
            depth += 1;
            s = after.strip_prefix(' ').unwrap_or(after);
        } else {
            return (s, depth);
        }
    }
}

fn strip_blockquote_prefixes(line: &str) -> &str {
    strip_blockquote_prefixes_with_depth(line).0
}

/// Check if trailing text after a CommonMark link destination is either empty or a valid
/// CommonMark link title (`"..."`, `'...'`, or `(...)`), rejecting prose like `[Update]: meeting moved to Friday`.
fn is_valid_commonmark_title_suffix(trailing: &str) -> bool {
    let t = trailing.trim();
    if t.is_empty() {
        return true;
    }
    let bytes = t.as_bytes();
    if bytes.len() < 2 {
        return false;
    }
    let (open, close) = match bytes[0] {
        b'"' => (b'"', b'"'),
        b'\'' => (b'\'', b'\''),
        b'(' => (b'(', b')'),
        _ => return false,
    };
    if *bytes.last().unwrap() != close {
        return false;
    }
    // Ensure no unescaped closing delimiter appears before the final character
    let mut escaped = false;
    for &b in &bytes[1..bytes.len() - 1] {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
        } else if b == close || (open == b'(' && b == b'(') {
            return false;
        }
    }
    !escaped
}

fn is_valid_ref_def_rest(raw_rest: &str) -> bool {
    let Some((_, _, dest, trailing)) = split_md_link_parts(raw_rest) else {
        return false;
    };
    !dest.is_empty() && is_valid_commonmark_title_suffix(trailing)
}

fn try_push_ref_def_link(
    path: &str,
    ref_label: &str,
    raw_rest: &str,
    links: &mut Vec<NoteLink>,
) -> bool {
    let Some((_, _, dest, trailing)) = split_md_link_parts(raw_rest) else {
        return false;
    };
    if dest.is_empty() || !is_valid_commonmark_title_suffix(trailing) {
        return false;
    }
    if dest.starts_with('#')
        || dest.starts_with('&')
        || has_uri_scheme(dest)
        || dest.contains('(')
        || dest.contains(')')
    {
        return true; // valid ref-def (e.g. external URL), just not a local vault note link
    }
    let decoded_dest = percent_decode_str(dest).decode_utf8_lossy();
    let (target_part, heading_part) = match decoded_dest.split_once('#') {
        Some((t, h)) => (
            t.trim(),
            if h.trim().is_empty() {
                None
            } else {
                Some(h.trim().to_string())
            },
        ),
        None => (decoded_dest.trim(), None),
    };
    if !target_part.is_empty()
        && (target_part.ends_with(".md")
            || target_part.ends_with(".MD")
            || !target_part.contains('.'))
    {
        let resolved_raw = resolve_relative_md_target_strict(path, target_part)
            .unwrap_or_else(|| target_part.to_string());
        links.push(NoteLink {
            target_raw: resolved_raw,
            target_path: None,
            alias: Some(ref_label.to_string()),
            heading: heading_part,
            is_markdown: true,
        });
    }
    true
}

fn rewrite_multiline_ref_continuation<F>(seg: &str, mut rewrite_dest: F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    let eol = if seg.ends_with("\r\n") {
        "\r\n"
    } else if seg.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    let line_no_eol = &seg[..seg.len() - eol.len()];
    let after_bq = strip_blockquote_prefixes(line_no_eol);
    let bq_prefix_len = line_no_eol.len() - after_bq.len();
    let bq_prefix = &line_no_eol[..bq_prefix_len];
    if !is_valid_ref_def_rest(after_bq) {
        return None;
    }
    let rebuilt = rewrite_dest(after_bq)?;
    Some(format!("{bq_prefix}{rebuilt}{eol}"))
}

fn heading_fragment_matches_occ(raw_frag: &str, old_heading: &str, occ: usize) -> bool {
    let decoded = percent_decode_str(raw_frag.trim()).decode_utf8_lossy();
    let dec = decoded.trim();
    let old = old_heading.trim();
    let old_slug = slugify_heading_fragment(old);
    if occ <= 1 {
        if raw_frag.trim().eq_ignore_ascii_case(old) || dec.eq_ignore_ascii_case(old) {
            return true;
        }
        if old_slug.is_empty() {
            return false;
        }
        // Match BOTH directly (for headings whose own slug starts with `h-`) AND with `h-` stripped!
        if slugify_heading_fragment(dec) == old_slug {
            return true;
        }
        if let Some(dec_no_prefix) = dec.strip_prefix("h-").or_else(|| dec.strip_prefix("H-")) {
            return slugify_heading_fragment(dec_no_prefix) == old_slug;
        }
        return false;
    }
    // For duplicate heading occurrences (occ >= 2), only explicit suffixed anchors
    // like `#repeat-1` or `#h-repeat-1` target this occurrence.
    if old_slug.is_empty() {
        return false;
    }
    let expected_dup_slug = format!("{old_slug}-{}", occ - 1);
    if dec.eq_ignore_ascii_case(&expected_dup_slug) {
        return true;
    }
    if let Some(dec_no_prefix) = dec.strip_prefix("h-").or_else(|| dec.strip_prefix("H-")) {
        return dec_no_prefix.eq_ignore_ascii_case(&expected_dup_slug);
    }
    false
}

fn encode_md_fragment_like_with_dup(
    new_heading: &str,
    old_raw_frag: &str,
    new_prior_same_slug_count: usize,
) -> String {
    let old_trimmed = old_raw_frag.trim();
    let new_slug = slugify_heading_fragment(new_heading);
    let suffixed_slug = if new_prior_same_slug_count > 0 {
        format!("{new_slug}-{new_prior_same_slug_count}")
    } else {
        new_slug
    };
    let is_h_prefixed_slug = old_trimmed
        .strip_prefix("h-")
        .is_some_and(|rest| {
            !rest.is_empty()
                && !rest.contains('%')
                && !rest.contains(' ')
                && rest
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        });
    if is_h_prefixed_slug {
        return format!("h-{suffixed_slug}");
    }
    if new_prior_same_slug_count > 0 {
        // Must use the exact disambiguated Comrak anchor slug when colliding with an earlier heading!
        return suffixed_slug;
    }
    if !old_trimmed.contains('%')
        && !old_trimmed.contains(' ')
        && old_trimmed
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return suffixed_slug;
    }
    encode_md_path_segment(new_heading)
}

/// Strictly resolve a relative Markdown path against `source_path`, returning `None`
/// if `..` attempts to climb above the vault root.
pub fn resolve_relative_md_target_strict(source_path: &str, target: &str) -> Option<String> {
    if target.starts_with('/') {
        let trimmed = target.trim_start_matches('/');
        return if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }
    let parent = Path::new(source_path).parent().unwrap_or(Path::new(""));
    let mut parts: Vec<String> = parent
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(String::from))
        .collect();
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other.to_string()),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

pub fn resolve_relative_md_target(source_path: &str, target: &str) -> String {
    resolve_relative_md_target_strict(source_path, target).unwrap_or_else(|| target.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frontmatter_tags_links_headings_aliases_and_setext() {
        let md = r#"---
title: Project Alpha
tags: [project, rust/async]
aliases: [Alpha, Proj A]
starred: true
---
# Project Alpha

See [[10-projects/beta|Beta]] and `[[ignored-inline]]` and #homelab.

Subhead
-------
Details here.

```markdown
# Not A Heading
[[ignored-fence]]
```
"#;
        let parsed = parse_markdown("10-projects/alpha.md", md);
        assert_eq!(parsed.title, "Project Alpha");
        assert!(parsed.starred);
        assert_eq!(parsed.aliases, vec!["Alpha", "Proj A"]);
        assert_eq!(parsed.tags, vec!["homelab", "project", "rust/async"]);
        assert_eq!(parsed.headings.len(), 2);
        assert_eq!(parsed.headings[0].text, "Project Alpha");
        assert_eq!(parsed.headings[0].body_line, 1);
        assert_eq!(parsed.headings[0].file_line, 7);
        assert_eq!(parsed.headings[1].text, "Subhead");
        assert_eq!(parsed.headings[1].level, 2);
        assert_eq!(parsed.links.len(), 1);
        assert_eq!(parsed.links[0].target_raw, "10-projects/beta");
    }

    #[test]
    fn edit_section_preserves_subsections_and_rejects_ambiguous() {
        let md = "# Doc\n\n## Tasks\nOld intro\n\n### Backend\nKeep me!\n\n## Done\nFinished.\n";
        let updated = edit_section("doc.md", md, "Tasks", "New intro", SectionEditMode::Replace, false).unwrap();
        assert!(updated.contains("New intro"));
        assert!(updated.contains("### Backend\nKeep me!"));
        assert!(updated.contains("## Done\nFinished."));

        let dup = "# Doc\n\n## Work\n### Notes\nA\n\n## Personal\n### Notes\nB\n";
        let err = edit_section("doc.md", dup, "Notes", "X", SectionEditMode::Replace, false).unwrap_err();
        assert!(matches!(err, VaultError::AmbiguousHeading { count: 2, .. }));

        let by_path = edit_section("doc.md", dup, "Personal > Notes", "Updated B", SectionEditMode::Replace, false).unwrap();
        assert!(by_path.contains("## Work\n### Notes\nA"));
        assert!(by_path.contains("## Personal\n### Notes\n\nUpdated B\n"));
    }

    #[test]
    fn rewrite_wikilinks_skips_frontmatter_and_code() {
        let md = "---\nnote: '[[alpha]]'\n---\nSee [[alpha|A]] and `[[alpha]]`.\n\n```\n[[alpha]]\n```\n";
        let (rewritten, count) = rewrite_wikilinks(md, "10-projects/alpha.md", "40-archive/alpha.md");
        assert_eq!(count, 1);
        assert!(rewritten.contains("note: '[[alpha]]'"));
        assert!(rewritten.contains("See [[40-archive/alpha|A]] and `[[alpha]]`."));
        assert!(rewritten.contains("```\n[[alpha]]\n```"));
    }

    #[test]
    fn prose_mention_requires_whole_word_outside_links_and_code() {
        let md = "Using `Rust Notes` in code or [[Rust Notes]] should not match.\nBut talking about Rust Notes in prose matches!\n";
        let hit = find_prose_mention(md, &["Rust Notes".to_string()]);
        assert!(hit.is_some());
        assert!(hit.unwrap().contains("«Rust Notes»"));

        let md_only_code = "Only `Rust Notes` and [[Rust Notes]] and Rust Notesian here.\n";
        assert!(find_prose_mention(md_only_code, &["Rust Notes".to_string()]).is_none());
    }
}
