use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::LazyLock;

use bitop_core::{Note, Vault, parser};
use comrak::html::Anchorizer;
use comrak::nodes::{AstNode, NodeHtmlBlock, NodeLink, NodeValue};
use comrak::{Arena, Options, format_html, parse_document};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use regex::Regex;
use serde::Serialize;

static INLINE_TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(!?\[\[[^\[\]\r\n]+\]\]|==[^=\r\n]+==|\$\$[^$\r\n]+\$\$|\$[^\s$\r\n](?:[^$\r\n]*[^\s$\r\n])?\$|(?:^|[\s,(])#[A-Za-z][A-Za-z0-9_/-]*)")
        .expect("valid inline token regex")
});

static INLINE_CODE_SPAN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`+[^`\r\n]+`+").expect("valid inline code regex"));

const ESCAPED_DOLLAR_SENTINEL: char = '\u{E000}';

static TASK_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^((?:\s*>\s*)*\s*(?:[-*+]|\d+[.)])\s+\[)([ xX])(\])")
        .expect("valid task line regex")
});

const MAX_EMBED_DEPTH: usize = 3;

#[derive(Debug, Clone, Serialize)]
pub struct RenderedHeading {
    pub level: u8,
    pub text: String,
    pub id: String,
    /// 1-based line number in the full `.md` file (including frontmatter).
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct RenderedNote {
    pub html: String,
    pub headings: Vec<RenderedHeading>,
}

/// Encode a vault path or query value safely for URL query parameters.
pub fn encode_query_value(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// Render a saved note for Reading View (interactive task checkboxes, stripped redundant H1,
/// AST-safe wikilinks, inline note/section transclusion, image embeds, highlights, callouts,
/// syntax-highlighted code blocks, scrollable tables, exact Outline IDs, strict XSS sanitization).
pub fn render_note(vault: &Vault, note: &Note) -> RenderedNote {
    let fm_line_offset = parser::frontmatter_line_count(&note.content, &note.body);
    let (lookup, exact_lookup) = build_target_lookups(vault);
    let mut visited = HashSet::new();
    visited.insert(note.path.clone());
    let mut embed_counter = 0usize;
    render_markdown_safe(
        Some(vault),
        &note.path,
        &note.body,
        Some(&note.title),
        fm_line_offset,
        &lookup,
        &exact_lookup,
        true,
        &visited,
        0,
        "h-",
        None,
        &mut embed_counter,
    )
}

/// Render unsaved Markdown for Split Live Preview (read-only checkboxes, AST-safe).
pub fn render_preview(vault: &Vault, path: &str, raw: &str) -> RenderedNote {
    let parsed = parser::parse_markdown(path, raw);
    let fm_line_offset = parser::frontmatter_line_count(raw, &parsed.body);
    let (lookup, exact_lookup) = build_target_lookups(vault);
    let mut visited = HashSet::new();
    if !path.is_empty() {
        visited.insert(path.to_string());
    }
    let mut embed_counter = 0usize;
    render_markdown_safe(
        Some(vault),
        path,
        &parsed.body,
        None,
        fm_line_offset,
        &lookup,
        &exact_lookup,
        false,
        &visited,
        0,
        "h-",
        None,
        &mut embed_counter,
    )
}

fn build_target_lookups(vault: &Vault) -> (HashMap<String, String>, HashMap<String, String>) {
    let entries = vault.all_notes_for_lookup().unwrap_or_default();
    (
        parser::build_canonical_target_map(&entries),
        parser::build_exact_path_map(&entries),
    )
}

fn comrak_options(header_id_prefix: &str) -> Options<'static> {
    let mut options = Options::default();
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    options.extension.footnotes = true;
    options.extension.alerts = true;
    options.extension.header_id_prefix = Some(header_id_prefix.to_string());
    options.extension.header_id_prefix_in_href = true;
    // All untrusted raw HTML nodes and dangerous link/image URLs are stripped/sanitized in the AST
    // BEFORE we emit our own strictly escaped HTML (<mark>, <img>, syntax-highlighted <pre>, embeds).
    options.render.r#unsafe = true;
    options
}

#[allow(clippy::too_many_arguments)]
fn render_markdown_safe(
    vault: Option<&Vault>,
    source_path: &str,
    body: &str,
    strip_leading_h1_title: Option<&str>,
    fm_line_offset: usize,
    lookup: &HashMap<String, String>,
    exact_lookup: &HashMap<String, String>,
    interactive_tasks: bool,
    visited: &HashSet<String>,
    depth: usize,
    header_id_prefix: &str,
    source_doc_footnotes: Option<&HashMap<String, String>>,
    embed_counter: &mut usize,
) -> RenderedNote {
    let res = catch_unwind(AssertUnwindSafe(|| {
        render_markdown_ast(
            vault,
            source_path,
            body,
            strip_leading_h1_title,
            fm_line_offset,
            lookup,
            exact_lookup,
            interactive_tasks,
            visited,
            depth,
            header_id_prefix,
            source_doc_footnotes,
            embed_counter,
        )
    }));

    match res {
        Ok(rendered) => rendered,
        Err(_) => RenderedNote {
            html: r#"<div class="markdown-alert markdown-alert-warning"><p class="markdown-alert-title">Render notice</p><p>This note contains Markdown syntax that could not be rendered cleanly. Switch to Edit view to inspect or fix the raw Markdown.</p></div>"#.to_string(),
            headings: Vec::new(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn render_markdown_ast(
    vault: Option<&Vault>,
    source_path: &str,
    body: &str,
    strip_leading_h1_title: Option<&str>,
    fm_line_offset: usize,
    lookup: &HashMap<String, String>,
    exact_lookup: &HashMap<String, String>,
    interactive_tasks: bool,
    visited: &HashSet<String>,
    depth: usize,
    header_id_prefix: &str,
    source_doc_footnotes: Option<&HashMap<String, String>>,
    embed_counter: &mut usize,
) -> RenderedNote {
    let protected_body = protect_escaped_dollars(body);
    let arena = Arena::new();
    let options = comrak_options(header_id_prefix);
    let root = parse_document(&arena, &protected_body, &options);

    // 1. Strip/neutralize any raw HTML blocks & inline HTML from user Markdown safely
    //    (wrapping HtmlBlock in Paragraph->Text so Document never gets an illegal Text child!).
    strip_raw_html_nodes(&arena, root);

    // 1b. Collect actual Comrak footnote labels in this document so `#fn-reference`
    //     links to an ordinary heading `## fn-reference` are NOT mistakenly skipped as footnotes.
    let footnote_labels = collect_footnote_labels(root);

    // 2. Sanitize every Link and Image URL against an allowlist, normalize same-note `#Heading`
    //    fragments to match Comrak's `h-...` (or `embed-N-h-...`) IDs, AND strictly resolve
    //    relative AND vault-absolute Markdown note links to `/note?path=...` matching the index!
    sanitize_and_resolve_urls_in_ast(
        &arena,
        root,
        source_path,
        exact_lookup,
        header_id_prefix,
        &footnote_labels,
        source_doc_footnotes,
    );

    // 3. Remove duplicate leading `# Title` H1 in Reading View so layout is: Title -> Properties -> Body.
    if let Some(expected_title) = strip_leading_h1_title
        && let Some(first) = root.first_child()
    {
        let is_matching_h1 = {
            let data = first.data.borrow();
            matches!(data.value, NodeValue::Heading(ref h) if h.level == 1)
                && collect_plain_text(first)
                    .trim()
                    .eq_ignore_ascii_case(expected_title.trim())
        };
        if is_matching_h1 {
            first.detach();
        }
    }

    // 4. Collect exact headings (with Comrak's exact rendered Anchorizer IDs + source line numbers)
    //    and exact 1-based source line numbers + labels of every TaskItem in rendered document order.
    let mut anchorizer = Anchorizer::new();
    let mut headings = Vec::new();
    let mut task_items: Vec<(usize, String)> = Vec::new();
    collect_headings_and_tasks(
        root,
        fm_line_offset,
        header_id_prefix,
        &mut anchorizer,
        &mut headings,
        &mut task_items,
    );
    let heading_id_set: HashSet<String> = headings.iter().map(|h| h.id.clone()).collect();
    if depth > 0 {
        // Remap any same-note `#embed-N-h-...` links pointing to headings OUTSIDE an embedded section
        // (e.g. `[other](#h-other)` inside `![[emb#Target]]`) back to `/note?path=<source>#h-other`.
        remap_missing_embed_anchors(root, source_path, header_id_prefix, &heading_id_set);
        headings.clear();
    }

    // 5. Upgrade fenced CodeBlocks into syntax-highlighted `.code-block` HTML with Copy buttons,
    //    and add `<wbr>` wrap hints after `,` / `/` inside long inline `<code>` spans (outside headings)
    //    so mobile reading views break cleanly at delimiters instead of mid-word.
    highlight_code_blocks_in_ast(&arena, root);
    insert_inline_code_wbr_in_ast(&arena, root, false);

    // 5b. Expand standalone `$$...$$` display math blocks before inline token rewrites.
    expand_display_math_blocks(&arena, root);

    // 6. Expand standalone block-level note embeds (`![[note]]` / `![[note#Heading]]`) before inline rewrites,
    //    using a single shared monotonically increasing `embed_counter` across all nested embeds!
    expand_block_note_embeds(
        &arena,
        root,
        vault,
        lookup,
        exact_lookup,
        visited,
        depth,
        embed_counter,
    );

    // 7. Rewrite Text nodes ONLY (never Code, CodeBlock, Link, Image) for [[wikilinks]],
    //    ![[embeds]], ==highlights==, inline math, and clickable #tags.
    rewrite_inline_tokens_in_ast(
        &arena,
        root,
        vault,
        lookup,
        header_id_prefix,
        &heading_id_set,
        visited,
        depth,
    );

    // 8. Render to HTML, namespace embedded footnotes so repeated embeds never duplicate fn/fnref IDs,
    //    and restore escaped `\$` sentinels to literal `$`.
    let mut html_out = String::new();
    let _ = format_html(root, &options, &mut html_out);
    if depth > 0 {
        let embed_ns = header_id_prefix.trim_end_matches("h-");
        if !embed_ns.is_empty() {
            html_out = html_out
                .replace(r#"id="fn-"#, &format!(r#"id="{embed_ns}fn-"#))
                .replace(r##"href="#fn-"##, &format!(r##"href="#{embed_ns}fn-"##))
                .replace(r#"id="fnref-"#, &format!(r#"id="{embed_ns}fnref-"#))
                .replace(r##"href="#fnref-"##, &format!(r##"href="#{embed_ns}fnref-"##));
        }
    }
    if html_out.contains(ESCAPED_DOLLAR_SENTINEL) {
        html_out = html_out.replace(ESCAPED_DOLLAR_SENTINEL, "$");
    }

    // 9. Attach exact `data-task-line` + accessible `aria-label` (or read-only `task-preview` in embeds/preview)
    //    to task checkboxes, skipping already-annotated embed checkboxes so embeds never steal host task lines!
    let html_with_tasks = annotate_task_checkboxes(&html_out, &task_items, interactive_tasks);
    let final_html = html_with_tasks
        .replace("<table>", r#"<div class="table-wrap"><table>"#)
        .replace("</table>", "</table></div>");

    RenderedNote {
        html: final_html,
        headings,
    }
}

/// Protect backslash-escaped `\$` outside fenced code blocks and inline code spans
/// so `\$escaped\$` renders as literal `$escaped$` rather than triggering inline math.
fn protect_escaped_dollars(body: &str) -> String {
    if !body.contains("\\$") {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    let mut in_fence = false;
    let mut fence_char = '`';
    let mut fence_len = 0usize;

    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let first = trimmed.chars().next();
        if matches!(first, Some('`') | Some('~')) {
            let ch = first.unwrap();
            let count = trimmed.chars().take_while(|&c| c == ch).count();
            if count >= 3 {
                if !in_fence {
                    in_fence = true;
                    fence_char = ch;
                    fence_len = count;
                    out.push_str(line);
                    continue;
                } else if ch == fence_char
                    && count >= fence_len
                    && trimmed.trim_end().len() == count
                {
                    in_fence = false;
                    out.push_str(line);
                    continue;
                }
            }
        }
        if in_fence || !line.contains("\\$") {
            out.push_str(line);
            continue;
        }

        let mut last = 0usize;
        for m in INLINE_CODE_SPAN_RE.find_iter(line) {
            if m.start() > last {
                replace_escaped_dollars_segment(&line[last..m.start()], &mut out);
            }
            out.push_str(m.as_str());
            last = m.end();
        }
        if last < line.len() {
            replace_escaped_dollars_segment(&line[last..], &mut out);
        }
    }
    out
}

fn replace_escaped_dollars_segment(seg: &str, out: &mut String) {
    let mut chars = seg.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek() {
                Some('$') => {
                    chars.next();
                    out.push(ESCAPED_DOLLAR_SENTINEL);
                }
                Some('\\') => {
                    chars.next();
                    out.push('\\');
                    out.push('\\');
                }
                _ => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
}

/// Expand standalone `$$...$$` (single-line or multi-line) math paragraphs into styled
/// `<div class="math-display">` blocks.
fn expand_display_math_blocks<'a>(arena: &'a Arena<'a>, node: &'a AstNode<'a>) {
    let mut child = node.first_child();
    while let Some(curr) = child {
        child = curr.next_sibling();
        if matches!(curr.data.borrow().value, NodeValue::Paragraph) {
            let mut plain = String::new();
            let mut all_text_like = true;
            for gc in curr.children() {
                match &gc.data.borrow().value {
                    NodeValue::Text(t) => plain.push_str(t),
                    NodeValue::SoftBreak | NodeValue::LineBreak => plain.push('\n'),
                    _ => {
                        all_text_like = false;
                        break;
                    }
                }
            }
            if all_text_like {
                let trimmed = plain.trim();
                if let Some(inner) = trimmed
                    .strip_prefix("$$")
                    .and_then(|s| s.strip_suffix("$$"))
                {
                    let inner_trimmed = inner.trim();
                    if !inner_trimmed.is_empty() {
                        let formatted_lines: Vec<String> = inner_trimmed
                            .lines()
                            .map(|l| format_math_unicode(l.trim()))
                            .collect();
                        let html = format!(
                            r#"<div class="math-display" role="math">{}</div>"#,
                            formatted_lines.join("<br />")
                        );
                        let mut hb = NodeHtmlBlock::default();
                        hb.block_type = 6;
                        hb.literal = html;
                        let html_node = arena.alloc(AstNode::from(NodeValue::HtmlBlock(hb)));
                        curr.insert_before(html_node);
                        curr.detach();
                        continue;
                    }
                }
            }
        }
        expand_display_math_blocks(arena, curr);
    }
}

/// Safely neutralize raw HTML authored in user Markdown:
/// - Pure HTML comments (`<!-- ... -->`) are hidden (matching Obsidian Reading View).
/// - Other `HtmlBlock` nodes are replaced with a `Paragraph` wrapping escaped `Text`
///   (never a bare `Text` child under `Document`, which would panic Comrak!).
/// - `HtmlInline` nodes are converted to plain `Text` nodes.
fn strip_raw_html_nodes<'a>(arena: &'a Arena<'a>, node: &'a AstNode<'a>) {
    let mut child = node.first_child();
    while let Some(curr) = child {
        child = curr.next_sibling();
        let kind = match &curr.data.borrow().value {
            NodeValue::HtmlBlock(b) => Some((true, b.literal.clone())),
            NodeValue::HtmlInline(s) => Some((false, s.clone())),
            _ => None,
        };
        match kind {
            Some((true, literal)) => {
                let trimmed = literal.trim();
                if trimmed.starts_with("<!--") && trimmed.ends_with("-->") {
                    curr.detach();
                } else {
                    let para = arena.alloc(AstNode::from(NodeValue::Paragraph));
                    let text = arena.alloc(AstNode::from(NodeValue::Text(
                        trimmed.to_string().into(),
                    )));
                    para.append(text);
                    curr.insert_before(para);
                    curr.detach();
                }
            }
            Some((false, literal)) => {
                let trimmed = literal.trim();
                if trimmed.starts_with("<!--") && trimmed.ends_with("-->") {
                    curr.detach();
                } else {
                    curr.data.borrow_mut().value = NodeValue::Text(literal.into());
                }
            }
            None => strip_raw_html_nodes(arena, curr),
        }
    }
}

/// Enforce a strict URL allowlist on every Link and Image node in the AST to prevent stored XSS,
/// AND resolve relative Markdown note links (e.g. `[Other](b.md)` or `./sub/note.md#Section`)
/// to `/note?path=...` matching the SQLite link index.
/// Unicode case folding matching Comrak's footnote label normalization
/// (handles German `ß` <-> `ss` and Greek final sigma `ς` <-> `σ` in addition to `.to_lowercase()`).
fn unicode_case_fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.trim().chars() {
        match ch {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ς' => out.push('σ'),
            other => {
                for lc in other.to_lowercase() {
                    if lc == 'ς' {
                        out.push('σ');
                    } else {
                        out.push(lc);
                    }
                }
            }
        }
    }
    out
}

/// Collect a map from Unicode-case-folded footnote label -> exact emitted `nfd.name` in Comrak.
fn collect_footnote_labels<'a>(node: &'a AstNode<'a>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for desc in node.descendants() {
        if let NodeValue::FootnoteDefinition(ref fd) = desc.data.borrow().value {
            let exact = fd.name.trim().to_string();
            let folded = unicode_case_fold(&exact);
            if !folded.is_empty() {
                out.entry(folded).or_insert(exact);
            }
        }
    }
    out
}

fn is_app_route_path(url: &str) -> bool {
    matches!(
        url,
        "/" | "/login" | "/logout" | "/welcome" | "/browse" | "/search" | "/graph" | "/activity"
            | "/trash" | "/daily" | "/new" | "/edit" | "/note" | "/manifest.json" | "/sw.js"
    ) || url.starts_with("/note?")
        || url.starts_with("/new?")
        || url.starts_with("/edit?")
        || url.starts_with("/browse?")
        || url.starts_with("/search?")
        || url.starts_with("/attachments/")
        || url.starts_with("/assets/")
        || url.starts_with("/_/")
}

fn remap_missing_embed_anchors<'a>(
    node: &'a AstNode<'a>,
    source_path: &str,
    header_id_prefix: &str,
    heading_id_set: &HashSet<String>,
) {
    let encoded_src = encode_query_value(source_path);
    let prefix_with_hash = format!("#{header_id_prefix}");
    for desc in node.descendants() {
        let mut data = desc.data.borrow_mut();
        if let NodeValue::Link(ref mut link) = data.value
            && let Some(rest) = link.url.strip_prefix(&prefix_with_hash)
            && !heading_id_set.contains(&link.url)
        {
            link.url = format!("/note?path={encoded_src}#h-{rest}");
        }
    }
}

fn format_cross_note_hash(h: &str) -> String {
    let trimmed = h.trim();
    if let Some(rest) = trimmed.strip_prefix("h-")
        && !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_lowercase() || c.is_numeric() || c == '-' || c == '_')
    {
        return format!("#{trimmed}");
    }
    let mut a = Anchorizer::new();
    format!("#h-{}", a.anchorize(trimmed))
}

/// Resolve a `#fn-...` or `#fnref-...` fragment against Comrak's emitted footnote definitions,
/// returning the canonical fragment (e.g. `fn-é` for `#fn-%C3%89` or `fn-ς` for `#fn-Σ`) so
/// case-variant manual links always match Comrak's emitted `id="fn-..."` target.
fn resolve_footnote_fragment(
    frag: &str,
    footnote_labels: &HashMap<String, String>,
) -> Option<String> {
    let decoded = percent_decode_str(frag).decode_utf8_lossy();
    if let Some(rest) = decoded.strip_prefix("fn-") {
        let folded = unicode_case_fold(rest);
        return footnote_labels
            .get(&folded)
            .map(|canonical| format!("fn-{canonical}"));
    }
    if let Some(rest) = decoded.strip_prefix("fnref-") {
        let folded = unicode_case_fold(rest);
        if let Some(canonical) = footnote_labels.get(&folded) {
            return Some(format!("fnref-{canonical}"));
        }
        if let Some((base, suffix)) = rest.rsplit_once('-')
            && !suffix.is_empty()
            && suffix.bytes().all(|b| b.is_ascii_digit())
            && let Some(canonical) = footnote_labels.get(&unicode_case_fold(base))
        {
            return Some(format!("fnref-{canonical}-{suffix}"));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn sanitize_and_resolve_urls_in_ast<'a>(
    arena: &'a Arena<'a>,
    node: &'a AstNode<'a>,
    source_path: &str,
    exact_lookup: &HashMap<String, String>,
    header_id_prefix: &str,
    footnote_labels: &HashMap<String, String>,
    source_doc_footnotes: Option<&HashMap<String, String>>,
) {
    let mut escaping_links: Vec<&'a AstNode<'a>> = Vec::new();
    for desc in node.descendants() {
        let mut mark_escaping = false;
        {
            let mut data = desc.data.borrow_mut();
            match &mut data.value {
                NodeValue::Link(link) if !is_safe_url(&link.url, false) => {
                    link.url = "#blocked-url".to_string();
                    link.title = "Blocked unsafe link URL".to_string();
                }
                NodeValue::Link(link) => {
                    let url = link.url.trim();
                    let lower = url.to_ascii_lowercase();
                    if let Some(frag) = url.strip_prefix('#') {
                        // Resolve real footnote anchors (`#fn-<label>` / `#fnref-<label>[-N]`) to the
                        // exact canonical ID emitted by Comrak (so `#fn-%C3%89` lands on `id="fn-%C3%A9"`).
                        let local_fn_frag = resolve_footnote_fragment(frag, footnote_labels);
                        // Inside a section embed (`![[note#Heading]]`), if a link targets a footnote whose
                        // definition lives in the full target note outside the extracted section, point to `/note?path=...#fn-...`!
                        let external_fn_frag = if local_fn_frag.is_none() {
                            source_doc_footnotes
                                .and_then(|full_fns| resolve_footnote_fragment(frag, full_fns))
                        } else {
                            None
                        };

                        if let Some(canon_fn) = local_fn_frag {
                            link.url = format!("#{canon_fn}");
                        } else if let Some(canon_fn) = external_fn_frag {
                            link.url = format!(
                                "/note?path={}#{canon_fn}",
                                encode_query_value(source_path)
                            );
                        } else if !frag.is_empty() {
                            if frag.starts_with(header_id_prefix) {
                                // Already matches this document's (or embed's) exact heading ID prefix.
                            } else if let Some(rest) = frag.strip_prefix("h-") {
                                // Inside an embed (`header_id_prefix == "embed-N-h-"`), remap `#h-target`
                                // to `#embed-N-h-target` so canonical heading links work inside embeds too!
                                link.url = format!("#{header_id_prefix}{rest}");
                            } else {
                                let decoded = percent_decode_str(frag).decode_utf8_lossy();
                                let mut a = Anchorizer::new();
                                let slug = a.anchorize(decoded.trim());
                                if !slug.is_empty() {
                                    link.url = format!("#{header_id_prefix}{slug}");
                                }
                            }
                        }
                    } else if !lower.starts_with("http://")
                        && !lower.starts_with("https://")
                        && !lower.starts_with("mailto:")
                        && !is_app_route_path(url)
                    {
                        let decoded = percent_decode_str(url).decode_utf8_lossy();
                        let (target_part, heading_part) = match decoded.split_once('#') {
                            Some((t, h)) => (t.trim(), if h.trim().is_empty() { None } else { Some(h.trim()) }),
                            None => (decoded.trim(), None),
                        };
                        if !target_part.is_empty()
                            && (target_part.ends_with(".md")
                                || target_part.ends_with(".MD")
                                || !target_part.contains('.'))
                        {
                            let hash = heading_part
                                .map(format_cross_note_hash)
                                .unwrap_or_default();
                            match parser::resolve_relative_md_target_strict(source_path, target_part) {
                                Some(rel) => {
                                    if let Some(resolved) = parser::resolve_wikilink_target(exact_lookup, &rel) {
                                        link.url = format!("/note?path={}{hash}", encode_query_value(resolved));
                                    } else if target_part.ends_with(".md") || target_part.ends_with(".MD") {
                                        link.url = format!("/new?path={}", encode_query_value(&rel));
                                        if link.title.is_empty() {
                                            link.title = "Create missing note".to_string();
                                        }
                                    }
                                }
                                None => {
                                    // Path climbed above vault root (`../../../../foo.md`): render matching
                                    // `wikilink-unresolved` diagnostic identical to escaping `[[../../../outside]]`.
                                    link.url = "#invalid-path".to_string();
                                    link.title = "Invalid path (escapes vault root)".to_string();
                                    mark_escaping = true;
                                }
                            }
                        }
                    }
                }
                NodeValue::Image(img) if !is_safe_url(&img.url, true) => {
                    img.url = String::new();
                    img.title = "Blocked unsafe image URL".to_string();
                }
                _ => {}
            }
        }
        if mark_escaping {
            escaping_links.push(desc);
        }
    }
    for link_node in escaping_links {
        let label = escape_html(&collect_plain_text(link_node));
        let html = format!(
            r##"<a class="wikilink-unresolved" href="#invalid-path" title="Invalid path (escapes vault root)">{label}</a>"##
        );
        let replacement = arena.alloc(AstNode::from(NodeValue::HtmlInline(html)));
        link_node.insert_before(replacement);
        link_node.detach();
    }
}

/// Allow only `http://`, `https://`, `mailto:` (links only), fragment `#...`, and relative paths.
/// Rejects `javascript:`, `vbscript:`, `data:`, control-char obfuscation, and protocol-relative `//`.
pub fn is_safe_url(raw: &str, is_image: bool) -> bool {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return false;
    }
    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with('#') {
        return !is_image;
    }
    if lower.starts_with("//") {
        return false;
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return true;
    }
    if !is_image && lower.starts_with("mailto:") {
        return true;
    }
    // Relative path: must not contain a scheme colon before the first `/`, `?`, or `#`.
    let scheme_prefix = lower.split(['/', '?', '#']).next().unwrap_or("");
    !scheme_prefix.contains(':')
}

fn highlight_code_blocks_in_ast<'a>(arena: &'a Arena<'a>, node: &'a AstNode<'a>) {
    let mut child = node.first_child();
    while let Some(curr) = child {
        child = curr.next_sibling();
        let cb_opt = match &curr.data.borrow().value {
            NodeValue::CodeBlock(cb) => Some((cb.info.clone(), cb.literal.clone())),
            _ => None,
        };
        if let Some((info, literal)) = cb_opt {
            let lang = info
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let highlighted = highlight_code(&lang, &literal);
            let lang_label = if lang.is_empty() {
                "text".to_string()
            } else {
                escape_html(&lang)
            };
            let class_attr = if lang.is_empty() {
                String::new()
            } else {
                format!(r#" class="language-{}""#, escape_html(&lang))
            };
            let html = format!(
                r#"<div class="code-block"><div class="code-block-header"><span class="code-lang">{lang_label}</span><button type="button" class="code-copy-btn" aria-label="Copy code block">Copy</button></div><pre><code{class_attr}>{highlighted}</code></pre></div>"#
            );
            let mut hb = NodeHtmlBlock::default();
            hb.block_type = 6;
            hb.literal = html;
            let html_node = arena.alloc(AstNode::from(NodeValue::HtmlBlock(hb)));
            curr.insert_before(html_node);
            curr.detach();
        } else {
            highlight_code_blocks_in_ast(arena, curr);
        }
    }
}

fn insert_inline_code_wbr_in_ast<'a>(
    arena: &'a Arena<'a>,
    node: &'a AstNode<'a>,
    in_heading: bool,
) {
    let mut child = node.first_child();
    while let Some(curr) = child {
        child = curr.next_sibling();
        let (is_heading, code_lit) = {
            let v = &curr.data.borrow().value;
            match v {
                NodeValue::Heading(_) => (true, None),
                NodeValue::Code(c)
                    if !in_heading
                        && c.literal.len() > 16
                        && (c.literal.contains(',') || c.literal.contains('/')) =>
                {
                    (false, Some(c.literal.clone()))
                }
                _ => (in_heading, None),
            }
        };
        if let Some(lit) = code_lit {
            let escaped = escape_html(&lit)
                .replace(',', ",<wbr>")
                .replace('/', "/<wbr>");
            let html_node = arena.alloc(AstNode::from(NodeValue::HtmlInline(format!(
                "<code>{escaped}</code>"
            ))));
            curr.insert_before(html_node);
            curr.detach();
        } else {
            insert_inline_code_wbr_in_ast(arena, curr, is_heading);
        }
    }
}

/// Expand standalone paragraph embeds like `![[note]]` or `![[note#Section]]` into rich
/// block-level `.embed-card` transclusions with cycle and depth protection.
#[allow(clippy::too_many_arguments)]
fn expand_block_note_embeds<'a>(
    arena: &'a Arena<'a>,
    node: &'a AstNode<'a>,
    vault: Option<&Vault>,
    lookup: &HashMap<String, String>,
    exact_lookup: &HashMap<String, String>,
    visited: &HashSet<String>,
    depth: usize,
    embed_counter: &mut usize,
) {
    let Some(vault) = vault else {
        return;
    };
    let mut child = node.first_child();
    while let Some(curr) = child {
        child = curr.next_sibling();
        let is_para = matches!(curr.data.borrow().value, NodeValue::Paragraph);
        if is_para {
            let only_text = curr.first_child().and_then(|fc| {
                if fc.next_sibling().is_none() {
                    match &fc.data.borrow().value {
                        NodeValue::Text(t) => Some(t.trim().to_string()),
                        _ => None,
                    }
                } else {
                    None
                }
            });
            if let Some(txt) = only_text
                && txt.starts_with("![[")
                && txt.ends_with("]]")
                && !txt[3..txt.len() - 2].contains("]]")
            {
                let inner = &txt[3..txt.len() - 2];
                let (target_and_heading, alias) = match inner.split_once('|') {
                    Some((th, a)) => (th.trim(), Some(a.trim())),
                    None => (inner.trim(), None),
                };
                let (target, heading) = match target_and_heading.split_once('#') {
                    Some((t, h)) => (t.trim(), Some(h.trim())),
                    None => (target_and_heading, None),
                };
                if !target.is_empty() && !is_image_filename(target) {
                    *embed_counter += 1;
                    let card_html = render_note_embed_card(
                        vault,
                        target,
                        heading,
                        alias,
                        lookup,
                        exact_lookup,
                        visited,
                        depth,
                        embed_counter,
                    );
                    let mut hb = NodeHtmlBlock::default();
                    hb.block_type = 6;
                    hb.literal = card_html;
                    let html_node = arena.alloc(AstNode::from(NodeValue::HtmlBlock(hb)));
                    curr.insert_before(html_node);
                    curr.detach();
                    continue;
                }
            }
        }
        expand_block_note_embeds(
            arena,
            curr,
            Some(vault),
            lookup,
            exact_lookup,
            visited,
            depth,
            embed_counter,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_note_embed_card(
    vault: &Vault,
    target: &str,
    heading: Option<&str>,
    alias: Option<&str>,
    lookup: &HashMap<String, String>,
    exact_lookup: &HashMap<String, String>,
    visited: &HashSet<String>,
    depth: usize,
    embed_counter: &mut usize,
) -> String {
    let Some(resolved_path) = parser::resolve_wikilink_target(lookup, target) else {
        let encoded = encode_query_value(target);
        let label = escape_html(alias.unwrap_or(target));
        return format!(
            r#"<div class="embed-card embed-missing"><div class="embed-header"><span class="embed-title">{label}</span><a class="embed-open" href="/new?path={encoded}">Create note</a></div><div class="embed-body"><p class="muted">Embedded note not found.</p></div></div>"#
        );
    };

    let encoded = encode_query_value(resolved_path);

    if depth >= MAX_EMBED_DEPTH || visited.contains(resolved_path) {
        let label = escape_html(alias.unwrap_or(target));
        let fallback_hash = heading
            .map(fallback_heading_anchor)
            .unwrap_or_default();
        let href = format!("/note?path={encoded}{fallback_hash}");
        return format!(
            r#"<div class="embed-card embed-cycle"><div class="embed-header"><a class="embed-title" href="{href}">{label}</a><span class="embed-badge">Cycle skipped</span></div></div>"#
        );
    }

    let Ok(target_note) = vault.read_note(resolved_path) else {
        let label = escape_html(alias.unwrap_or(target));
        let fallback_hash = heading
            .map(fallback_heading_anchor)
            .unwrap_or_default();
        let href = format!("/note?path={encoded}{fallback_hash}");
        return format!(
            r#"<div class="embed-card embed-missing"><div class="embed-header"><a class="embed-title" href="{href}">{label}</a></div><div class="embed-body"><p class="muted">Could not load embedded note.</p></div></div>"#
        );
    };

    let hash = heading
        .map(|h| resolve_target_heading_anchor(&target_note, h))
        .unwrap_or_default();
    let href = format!("/note?path={encoded}{hash}");

    let mut next_visited = visited.clone();
    next_visited.insert(target_note.path.clone());

    let (snippet_md, strip_title, full_doc_footnotes) = if let Some(h) = heading {
        let (full_fns, full_fn_defs) = {
            let fn_arena = Arena::new();
            let fn_opts = comrak_options("h-");
            let fn_root = parse_document(&fn_arena, &target_note.body, &fn_opts);
            let labels = collect_footnote_labels(fn_root);
            let defs = extract_footnote_definition_blocks(fn_root, &target_note.body);
            (Some(labels), defs)
        };
        match parser::extract_section(&target_note.path, &target_note.content, h, true) {
            Ok(sec) => {
                let with_fns = append_referenced_footnote_defs(sec, &full_fn_defs);
                (with_fns, None, full_fns)
            }
            Err(bitop_core::VaultError::AmbiguousHeading {
                count,
                candidates_hint,
                ..
            }) => (
                format!(
                    "*Section `{}` is ambiguous in `{}` ({} matching headings: {}).*",
                    h, target_note.title, count, candidates_hint
                ),
                None,
                full_fns,
            ),
            Err(_) => (
                format!("*Section `{}` not found in `{}`.*", h, target_note.title),
                None,
                full_fns,
            ),
        }
    } else {
        (target_note.body.clone(), Some(target_note.title.as_str()), None)
    };

    let embed_prefix = format!("embed-{}-h-", *embed_counter);
    let rendered = render_markdown_safe(
        Some(vault),
        &target_note.path,
        &snippet_md,
        strip_title,
        0,
        lookup,
        exact_lookup,
        false,
        &next_visited,
        depth + 1,
        &embed_prefix,
        full_doc_footnotes.as_ref(),
        embed_counter,
    );

    let header_title = match (alias, heading) {
        (Some(a), _) => escape_html(a),
        (None, Some(h)) => format!("{} › {}", escape_html(&target_note.title), escape_html(h)),
        (None, None) => escape_html(&target_note.title),
    };

    format!(
        r#"<div class="embed-card"><div class="embed-header"><a class="embed-title" href="{href}">{header_title}</a><a class="embed-open" href="{href}" aria-label="Open embedded note">↗ Open</a></div><div class="embed-body">{}</div></div>"#,
        rendered.html
    )
}

/// Fallback `#h-...` anchor using the leaf segment of a hierarchical heading query.
fn fallback_heading_anchor(h: &str) -> String {
    let leaf = h
        .rsplit('>')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(h);
    let mut a = Anchorizer::new();
    format!("#h-{}", a.anchorize(leaf))
}

/// Resolve a heading query (`"Heading"` or `"Second > Child"`) against `target_note` using
/// Comrak's exact `Anchorizer` sequence so duplicate leaf headings under different parents
/// (e.g. `Second > Child`) link to `#h-child-1` instead of `#h-child`!
fn resolve_target_heading_anchor(target_note: &Note, heading_query: &str) -> String {
    if let Some(target_line) =
        parser::resolve_heading_body_line(&target_note.path, &target_note.content, heading_query)
    {
        let arena = Arena::new();
        let opts = comrak_options("h-");
        let root = parse_document(&arena, &target_note.body, &opts);
        // Mirror Reading View's leading H1 strip so duplicate-heading suffixes match the target page!
        if let Some(first) = root.first_child() {
            let is_matching_h1 = {
                let data = first.data.borrow();
                matches!(data.value, NodeValue::Heading(ref h) if h.level == 1)
                    && collect_plain_text(first)
                        .trim()
                        .eq_ignore_ascii_case(target_note.title.trim())
            };
            if is_matching_h1 {
                first.detach();
            }
        }
        let mut anchorizer = Anchorizer::new();
        for desc in root.descendants() {
            let start_line = {
                let data = desc.data.borrow();
                if matches!(data.value, NodeValue::Heading(_)) {
                    data.sourcepos.start.line
                } else {
                    continue;
                }
            };
            let slug = anchorizer.anchorize(&rendered_heading_plain_text(desc));
            if start_line == target_line && !slug.is_empty() {
                return format!("#h-{slug}");
            }
        }
    }
    fallback_heading_anchor(heading_query)
}

/// Extract raw Markdown blocks for every `NodeValue::FootnoteDefinition` in `body`
/// using Comrak's exact `sourcepos` line spans (skipping code fences automatically).
fn extract_footnote_definition_blocks<'a>(
    root: &'a AstNode<'a>,
    body: &str,
) -> Vec<(String, String)> {
    let lines: Vec<&str> = body.lines().collect();
    let mut out = Vec::new();
    for desc in root.descendants() {
        let data = desc.data.borrow();
        if let NodeValue::FootnoteDefinition(ref def) = data.value {
            let start = data.sourcepos.start.line;
            let end = data.sourcepos.end.line;
            if start >= 1 && end >= start && end <= lines.len() {
                let block = lines[start - 1..end].join("\n");
                out.push((unicode_case_fold(&def.name), block));
            }
        }
    }
    out
}

/// Carry over out-of-section footnote definitions from the full source note into an extracted
/// section embed (`![[note#Heading]]`). Comrak's own native Unicode case-folding resolves all
/// referenced footnotes (including `[^Σ]`/`[^ς]`, `[^Straße]`/`[^STRASSE]`, `[^É]`/`[^é]`,
/// and transitive footnotes) and automatically drops any unreferenced definitions.
fn append_referenced_footnote_defs(
    mut section_md: String,
    full_defs: &[(String, String)],
) -> String {
    if full_defs.is_empty() || !section_md.contains("[^") {
        return section_md;
    }
    let existing_labels = {
        let arena = Arena::new();
        let opts = comrak_options("h-");
        let root = parse_document(&arena, &section_md, &opts);
        collect_footnote_labels(root)
    };
    for (label, block) in full_defs {
        if existing_labels.contains_key(label) {
            continue;
        }
        if !section_md.ends_with('\n') {
            section_md.push('\n');
        }
        section_md.push('\n');
        section_md.push_str(block);
        section_md.push('\n');
    }
    section_md
}

fn collect_plain_text<'a>(node: &'a AstNode<'a>) -> String {
    let mut out = String::new();
    for desc in node.descendants() {
        match &desc.data.borrow().value {
            NodeValue::Text(t) => out.push_str(t),
            NodeValue::Code(c) => out.push_str(&c.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
            _ => {}
        }
    }
    out
}

/// Expand inline wikilink/highlight tokens in raw heading text to their exact post-rewrite
/// display text (`[[foo|Child]]` -> `Child`, `==hi==` -> `hi`), matching what Comrak's `format_html`
/// anchorizer sees after `rewrite_inline_tokens_in_ast`.
fn expand_inline_display_text(raw: &str) -> String {
    if !raw.contains("[[") && !raw.contains("==") {
        return raw.to_string();
    }
    INLINE_TOKEN_RE
        .replace_all(raw, |caps: &regex::Captures| {
            let full = caps.get(0).map(|m| m.as_str()).unwrap_or("");
            if let Some(inner) = full.strip_prefix("![[").and_then(|s| s.strip_suffix("]]")) {
                let (th, alias) = match inner.split_once('|') {
                    Some((a, b)) => (a.trim(), Some(b.trim())),
                    None => (inner.trim(), None),
                };
                return alias.unwrap_or(th).to_string();
            }
            if let Some(inner) = full.strip_prefix("[[").and_then(|s| s.strip_suffix("]]")) {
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
                    return h.unwrap_or("").to_string();
                }
                return t.to_string();
            }
            if let Some(inner) = full.strip_prefix("==").and_then(|s| s.strip_suffix("==")) {
                return inner.to_string();
            }
            full.to_string()
        })
        .into_owned()
}

fn rendered_heading_plain_text<'a>(node: &'a AstNode<'a>) -> String {
    let mut out = String::new();
    for desc in node.descendants() {
        match &desc.data.borrow().value {
            NodeValue::Text(t) => out.push_str(&expand_inline_display_text(t)),
            NodeValue::Code(c) => out.push_str(&c.literal),
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(' '),
            _ => {}
        }
    }
    out
}

fn collect_headings_and_tasks<'a>(
    node: &'a AstNode<'a>,
    fm_line_offset: usize,
    header_id_prefix: &str,
    anchorizer: &mut Anchorizer,
    headings: &mut Vec<RenderedHeading>,
    task_items: &mut Vec<(usize, String)>,
) {
    for desc in node.descendants() {
        let data = desc.data.borrow();
        match &data.value {
            NodeValue::Heading(h) => {
                let text = rendered_heading_plain_text(desc).trim().to_string();
                let slug = anchorizer.anchorize(&text);
                let line = data.sourcepos.start.line + fm_line_offset;
                headings.push(RenderedHeading {
                    level: h.level,
                    text,
                    id: format!("#{header_id_prefix}{slug}"),
                    line,
                });
            }
            NodeValue::TaskItem(_) => {
                let line = data.sourcepos.start.line + fm_line_offset;
                let mut label = String::new();
                if let Some(first_child) = desc.first_child()
                    && !matches!(first_child.data.borrow().value, NodeValue::List(_))
                {
                    for d in first_child.descendants() {
                        match &d.data.borrow().value {
                            NodeValue::SoftBreak | NodeValue::LineBreak => break,
                            NodeValue::Text(t) => label.push_str(t),
                            NodeValue::Code(c) => label.push_str(&c.literal),
                            _ => {}
                        }
                    }
                }
                task_items.push((line, label.trim().to_string()));
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rewrite_inline_tokens_in_ast<'a>(
    arena: &'a Arena<'a>,
    node: &'a AstNode<'a>,
    vault: Option<&Vault>,
    lookup: &HashMap<String, String>,
    header_id_prefix: &str,
    heading_id_set: &HashSet<String>,
    visited: &HashSet<String>,
    depth: usize,
) {
    if matches!(
        node.data.borrow().value,
        NodeValue::Code(_)
            | NodeValue::CodeBlock(_)
            | NodeValue::Link(_)
            | NodeValue::Image(_)
            | NodeValue::HtmlBlock(_)
            | NodeValue::HtmlInline(_)
    ) {
        return;
    }

    let mut child = node.first_child();
    while let Some(curr) = child {
        child = curr.next_sibling();
        let text_opt = match &curr.data.borrow().value {
            NodeValue::Text(t) => Some(t.to_string()),
            _ => None,
        };

        if let Some(text) = text_opt {
            if !INLINE_TOKEN_RE.is_match(&text) {
                continue;
            }
            let mut last = 0usize;
            for m in INLINE_TOKEN_RE.find_iter(&text) {
                if m.start() > last {
                    let before = arena.alloc(AstNode::from(NodeValue::Text(
                        text[last..m.start()].to_string().into(),
                    )));
                    curr.insert_before(before);
                }
                let token = m.as_str();
                emit_inline_token(
                    arena,
                    curr,
                    token,
                    vault,
                    lookup,
                    header_id_prefix,
                    heading_id_set,
                    visited,
                    depth,
                );
                last = m.end();
            }
            if last < text.len() {
                let after = arena.alloc(AstNode::from(NodeValue::Text(
                    text[last..].to_string().into(),
                )));
                curr.insert_before(after);
            }
            curr.detach();
        } else {
            rewrite_inline_tokens_in_ast(
                arena,
                curr,
                vault,
                lookup,
                header_id_prefix,
                heading_id_set,
                visited,
                depth,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_inline_token<'a>(
    arena: &'a Arena<'a>,
    anchor_node: &'a AstNode<'a>,
    token: &str,
    vault: Option<&Vault>,
    lookup: &HashMap<String, String>,
    header_id_prefix: &str,
    heading_id_set: &HashSet<String>,
    _visited: &HashSet<String>,
    _depth: usize,
) {
    // 1. Highlight `==text==`: keep inner text as a real `NodeValue::Text` node between
    //    `<mark>` / `</mark>` so Comrak's heading Anchorizer sees the text (`## ==Shine==` -> `id="h-shine"`!)
    if let Some(inner) = token.strip_prefix("==").and_then(|s| s.strip_suffix("==")) {
        anchor_node.insert_before(arena.alloc(AstNode::from(NodeValue::HtmlInline(
            "<mark>".to_string(),
        ))));
        anchor_node.insert_before(arena.alloc(AstNode::from(NodeValue::Text(
            inner.to_string().into(),
        ))));
        anchor_node.insert_before(arena.alloc(AstNode::from(NodeValue::HtmlInline(
            "</mark>".to_string(),
        ))));
        return;
    }

    // 1b. Inline Math `$$expr$$` or `$expr$`
    if let Some(inner) = token
        .strip_prefix("$$")
        .and_then(|s| s.strip_suffix("$$"))
        .or_else(|| token.strip_prefix('$').and_then(|s| s.strip_suffix('$')))
    {
        let formatted = format_math_unicode(inner.trim());
        let html_node = arena.alloc(AstNode::from(NodeValue::HtmlInline(format!(
            r#"<span class="math-inline" role="math">{formatted}</span>"#
        ))));
        anchor_node.insert_before(html_node);
        return;
    }

    // 2. Wikilink or Embed (`[[...]]` or `![[...]]`)
    if token.starts_with("[[") || token.starts_with("![[") {
        let is_embed = token.starts_with('!');
        let inner = token
            .trim_start_matches('!')
            .trim_start_matches("[[")
            .trim_end_matches("]]");
        let (target_and_heading, alias) = match inner.split_once('|') {
            Some((th, a)) => (th.trim(), Some(a.trim())),
            None => (inner.trim(), None),
        };
        let (target, heading) = match target_and_heading.split_once('#') {
            Some((t, h)) => (t.trim(), Some(h.trim())),
            None => (target_and_heading, None),
        };
        // Same-note heading link `[[#Section A]]` or `[[#Section A|Jump]]`
        if target.is_empty() {
            if let Some(h) = heading
                && !h.is_empty()
            {
                let mut a = Anchorizer::new();
                let url = format!("#{header_id_prefix}{}", a.anchorize(h));
                let display = alias.unwrap_or(h);
                if !heading_id_set.contains(&url) {
                    let escaped_disp = escape_html(display);
                    let escaped_url = escape_html(&url);
                    let html = format!(
                        r#"<a class="wikilink-unresolved" href="{escaped_url}" title="Heading not found in this note">{escaped_disp}</a>"#
                    );
                    let node = arena.alloc(AstNode::from(NodeValue::HtmlInline(html)));
                    anchor_node.insert_before(node);
                    return;
                }
                let link = NodeLink::new(url, String::new());
                let link_node = arena.alloc(AstNode::from(NodeValue::Link(Box::new(link))));
                link_node.append(arena.alloc(AstNode::from(NodeValue::Text(
                    display.to_string().into(),
                ))));
                anchor_node.insert_before(link_node);
                return;
            }
            let plain = arena.alloc(AstNode::from(NodeValue::Text(token.to_string().into())));
            anchor_node.insert_before(plain);
            return;
        }

        // Image embed `![[attachments/foo.png]]` or `![[foo.png]]`
        if is_embed && is_image_filename(target) {
            let rel = target.trim_start_matches('/');
            let src = format!(
                "/attachments/{}",
                rel.trim_start_matches("attachments/")
                    .split('/')
                    .map(encode_query_value)
                    .collect::<Vec<_>>()
                    .join("/")
            );
            let alt = escape_html(alias.unwrap_or(target));
            let html = format!(
                r#"<img class="embed-img" src="{src}" alt="{alt}" loading="lazy" />"#
            );
            let img_node = arena.alloc(AstNode::from(NodeValue::HtmlInline(html)));
            anchor_node.insert_before(img_node);
            return;
        }

        // Mid-sentence inline note embed (inside a <p>): emit valid phrasing HTML (never <div> inside <p>!)
        // and display the resolved note's human title instead of a raw vault path.
        if is_embed
            && let Some(v) = vault
            && let Some(resolved_path) = parser::resolve_wikilink_target(lookup, target)
        {
            let encoded = encode_query_value(resolved_path);
            let target_note = v.read_note(resolved_path).ok();
            let hash = heading
                .map(|h| match target_note.as_ref() {
                    Some(tn) => resolve_target_heading_anchor(tn, h),
                    None => fallback_heading_anchor(h),
                })
                .unwrap_or_default();
            let href = format!("/note?path={encoded}{hash}");
            let note_title = target_note
                .map(|n| n.title)
                .unwrap_or_else(|| target.to_string());
            let label_text = match (alias, heading) {
                (Some(a), _) => a.to_string(),
                (None, Some(h)) if !h.is_empty() => format!("{note_title} › {h}"),
                (None, _) => note_title,
            };
            let label = escape_html(&label_text);
            let html = format!(
                r#"<span class="embed-inline"><a href="{href}">↗ {label}</a></span>"#
            );
            let embed_node = arena.alloc(AstNode::from(NodeValue::HtmlInline(html)));
            anchor_node.insert_before(embed_node);
            return;
        }

        let display = alias.unwrap_or(target);
        if let Some(resolved_path) = parser::resolve_wikilink_target(lookup, target) {
            let encoded = encode_query_value(resolved_path);
            let hash = heading
                .map(|h| match vault.and_then(|v| v.read_note(resolved_path).ok()) {
                    Some(tn) => resolve_target_heading_anchor(&tn, h),
                    None => fallback_heading_anchor(h),
                })
                .unwrap_or_default();
            let url = format!("/note?path={encoded}{hash}");
            let link = NodeLink::new(url, String::new());
            let link_node = arena.alloc(AstNode::from(NodeValue::Link(Box::new(link))));
            link_node.append(arena.alloc(AstNode::from(NodeValue::Text(
                display.to_string().into(),
            ))));
            anchor_node.insert_before(link_node);
        } else if target.starts_with('/')
            || target.replace('\\', "/").split('/').any(|seg| seg == "..")
        {
            // Vault-escaping wikilink (`[[../../../outside]]`): match Markdown links & inspector
            let escaped_disp = escape_html(display);
            let html = format!(
                r##"<a class="wikilink-unresolved" href="#invalid-path" title="Invalid path (escapes vault root)">{escaped_disp}</a>"##
            );
            let node = arena.alloc(AstNode::from(NodeValue::HtmlInline(html)));
            anchor_node.insert_before(node);
        } else {
            let encoded = encode_query_value(target);
            let url = format!("/new?path={encoded}");
            let link = NodeLink::new(url, "Create missing note".to_string());
            let link_node = arena.alloc(AstNode::from(NodeValue::Link(Box::new(link))));
            link_node.append(arena.alloc(AstNode::from(NodeValue::Text(
                display.to_string().into(),
            ))));
            anchor_node.insert_before(link_node);
        }
        return;
    }

    // 3. Inline `#tag`
    if let Some(hash_idx) = token.find('#') {
        if hash_idx > 0 {
            let prefix = arena.alloc(AstNode::from(NodeValue::Text(
                token[..hash_idx].to_string().into(),
            )));
            anchor_node.insert_before(prefix);
        }
        let tag_raw = &token[hash_idx + 1..];
        let tag_norm = parser::normalize_tag(tag_raw);
        let href = format!("/browse?tag={}", encode_query_value(&tag_norm));
        let escaped_tag = escape_html(tag_raw);
        let html = format!(r#"<a class="tag-pill inline-tag" href="{href}">#{escaped_tag}</a>"#);
        let tag_node = arena.alloc(AstNode::from(NodeValue::HtmlInline(html)));
        anchor_node.insert_before(tag_node);
    }
}

/// Fast, zero-dependency, theme-aware syntax highlighter for common technical languages.
fn highlight_code(lang: &str, code: &str) -> String {
    let keywords: &[&str] = match lang {
        "rust" | "rs" => &[
            "fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "for", "in", "while",
            "loop", "if", "else", "match", "return", "async", "await", "use", "mod", "crate",
            "self", "Self", "super", "where", "type", "const", "static", "ref", "move", "true",
            "false", "Some", "None", "Ok", "Err",
        ],
        "js" | "ts" | "javascript" | "typescript" | "jsx" | "tsx" => &[
            "function", "const", "let", "var", "return", "if", "else", "for", "while", "async",
            "await", "import", "export", "from", "class", "extends", "new", "try", "catch",
            "throw", "interface", "type", "true", "false", "null", "undefined",
        ],
        "python" | "py" => &[
            "def", "class", "return", "if", "elif", "else", "for", "in", "while", "import", "from",
            "as", "with", "try", "except", "finally", "async", "await", "yield", "lambda", "pass",
            "True", "False", "None", "and", "or", "not",
        ],
        "bash" | "sh" | "zsh" | "shell" => &[
            "if", "then", "else", "fi", "for", "do", "done", "while", "case", "esac", "export",
            "local", "function", "return", "exit", "sudo", "kubectl", "helm", "cargo", "git",
            "docker", "curl",
        ],
        "sql" => &[
            "SELECT", "FROM", "WHERE", "JOIN", "LEFT", "INNER", "ON", "AND", "OR", "NOT", "ORDER",
            "BY", "GROUP", "LIMIT", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE",
            "CREATE", "TABLE", "INDEX", "EXISTS", "AS", "DESC", "ASC",
        ],
        "go" | "golang" => &[
            "func", "package", "import", "type", "struct", "interface", "var", "const", "return",
            "if", "else", "for", "range", "go", "defer", "chan", "select", "case", "default",
            "true", "false", "nil",
        ],
        "yaml" | "yml" | "toml" => &["true", "false", "null"],
        "json" => &["true", "false", "null"],
        _ => &[],
    };

    if keywords.is_empty() && !matches!(lang, "yaml" | "yml" | "toml" | "json") {
        return escape_html(code);
    }

    let hash_comments = matches!(
        lang,
        "python" | "py" | "bash" | "sh" | "zsh" | "shell" | "yaml" | "yml" | "toml" | "dockerfile"
    );
    let slash_comments = matches!(
        lang,
        "rust" | "rs" | "js" | "ts" | "javascript" | "typescript" | "jsx" | "tsx" | "go" | "golang"
    );
    let dash_comments = lang == "sql";

    let mut out = String::with_capacity(code.len() * 2);
    for line in code.split_inclusive('\n') {
        let bytes = line.as_bytes();
        let mut i = 0usize;

        // YAML/TOML leading key highlighting (`key: value` or `key = value`)
        if matches!(lang, "yaml" | "yml" | "toml") {
            let trimmed_start = line.len() - line.trim_start().len();
            let rest = &line[trimmed_start..];
            if !rest.starts_with('#')
                && !rest.starts_with('-')
                && let Some(sep) = rest.find(if lang == "toml" { '=' } else { ':' })
                && sep > 0
                && !rest[..sep].contains('"')
                && !rest[..sep].contains('\'')
            {
                out.push_str(&escape_html(&line[..trimmed_start]));
                out.push_str(r#"<span class="hl-key">"#);
                out.push_str(&escape_html(&rest[..sep]));
                out.push_str("</span>");
                i = trimmed_start + sep;
            }
        }

        while i < bytes.len() {
            let rest = &line[i..];

            // Line comments
            if (hash_comments && rest.starts_with('#'))
                || (slash_comments && rest.starts_with("//"))
                || (dash_comments && rest.starts_with("--"))
            {
                let comment = rest.trim_end_matches('\n');
                out.push_str(r#"<span class="hl-cmt">"#);
                out.push_str(&escape_html(comment));
                out.push_str("</span>");
                if rest.ends_with('\n') {
                    out.push('\n');
                }
                break;
            }

            // Quoted strings
            let b = bytes[i];
            if b == b'"' || b == b'\'' {
                let quote = b;
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == quote {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                let s = &line[start..i];
                // JSON object key vs string value
                let is_json_key = lang == "json" && line[i..].trim_start().starts_with(':');
                let cls = if is_json_key { "hl-key" } else { "hl-str" };
                out.push_str(&format!(r#"<span class="{cls}">{}</span>"#, escape_html(s)));
                continue;
            }

            // Numbers
            if b.is_ascii_digit()
                && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_')
            {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
                {
                    i += 1;
                }
                out.push_str(&format!(
                    r#"<span class="hl-num">{}</span>"#,
                    escape_html(&line[start..i])
                ));
                continue;
            }

            // Identifiers / Keywords / Types
            if b.is_ascii_alphabetic() || b == b'_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &line[start..i];
                let is_kw = if lang == "sql" {
                    keywords.iter().any(|k| k.eq_ignore_ascii_case(word))
                } else {
                    keywords.contains(&word)
                };
                if is_kw {
                    out.push_str(&format!(
                        r#"<span class="hl-kw">{}</span>"#,
                        escape_html(word)
                    ));
                } else if word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    && word.len() > 1
                    && !matches!(lang, "yaml" | "yml" | "toml" | "json" | "bash" | "sh" | "zsh")
                {
                    out.push_str(&format!(
                        r#"<span class="hl-type">{}</span>"#,
                        escape_html(word)
                    ));
                } else {
                    out.push_str(&escape_html(word));
                }
                continue;
            }

            // Regular UTF-8 char
            let ch = rest.chars().next().unwrap();
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                _ => out.push(ch),
            }
            i += ch.len_utf8();
        }
    }
    out
}

fn is_image_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".gif")
        || lower.ends_with(".webp")
}

fn format_math_unicode(raw: &str) -> String {
    let mut s = raw
        .replace("\\alpha", "α")
        .replace("\\beta", "β")
        .replace("\\gamma", "γ")
        .replace("\\delta", "δ")
        .replace("\\lambda", "λ")
        .replace("\\mu", "μ")
        .replace("\\pi", "π")
        .replace("\\sigma", "σ")
        .replace("\\omega", "ω")
        .replace("\\sum", "∑")
        .replace("\\prod", "∏")
        .replace("\\int", "∫")
        .replace("\\infty", "∞")
        .replace("\\pm", "±")
        .replace("\\times", "×")
        .replace("\\cdot", "·")
        .replace("\\leq", "≤")
        .replace("\\geq", "≥")
        .replace("\\neq", "≠")
        .replace("\\approx", "≈")
        .replace("\\rightarrow", "→")
        .replace("\\to", "→")
        .replace("\\leftarrow", "←")
        .replace("\\Rightarrow", "⇒");
    // Render simple `^n` superscripts and `_n` subscripts safely after HTML-escaping.
    s = escape_html(&s);
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if (chars[i] == '^' || chars[i] == '_') && i + 1 < chars.len() {
            let tag = if chars[i] == '^' { "sup" } else { "sub" };
            i += 1;
            if chars[i] == '{' {
                i += 1;
                let mut inner = String::new();
                while i < chars.len() && chars[i] != '}' {
                    inner.push(chars[i]);
                    i += 1;
                }
                if i < chars.len() && chars[i] == '}' {
                    i += 1;
                }
                out.push_str(&format!("<{tag}>{inner}</{tag}>"));
            } else {
                out.push_str(&format!("<{tag}>{}</{tag}>", chars[i]));
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn annotate_task_checkboxes(
    html: &str,
    task_items: &[(usize, String)],
    interactive: bool,
) -> String {
    let mut out = String::with_capacity(html.len() + 128);
    let mut rest = html;
    let needle = r#"<input type="checkbox" "#;
    let mut idx = 0usize;

    while let Some(pos) = rest.find(needle) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + needle.len()..];
        if let Some(end) = after.find("/>") {
            let attrs = &after[..end];
            // Skip checkboxes already annotated by an embedded note card so embedded checkboxes
            // NEVER consume host task lines or mutate the wrong note!
            if attrs.contains(r#"class="task-preview""#) || attrs.contains(r#"class="task-toggle""#) {
                out.push_str(needle);
                out.push_str(attrs);
                out.push_str("/>");
                rest = &after[end + 2..];
                continue;
            }
            let item = task_items.get(idx);
            let label = item.map(|(_, l)| l.as_str()).unwrap_or("");
            let aria_raw = if interactive {
                if label.is_empty() {
                    "Toggle task".to_string()
                } else {
                    format!("Toggle task: {label}")
                }
            } else if label.is_empty() {
                "Task checkbox (read-only)".to_string()
            } else {
                format!("Task: {label}")
            };
            let aria = escape_html(&aria_raw);
            if interactive && let Some(&(line, _)) = item {
                let cleaned = attrs
                    .replace(r#"disabled="" "#, "")
                    .replace(r#"disabled="""#, "");
                out.push_str(&format!(
                    r#"<input type="checkbox" class="task-toggle" data-task-line="{line}" aria-label="{aria}" {cleaned}/>"#
                ));
            } else {
                out.push_str(&format!(
                    r#"<input type="checkbox" class="task-preview" aria-label="{aria}" {attrs}/>"#
                ));
            }
            idx += 1;
            rest = &after[end + 2..];
        } else {
            out.push_str(needle);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Toggle the Markdown task checkbox (`[ ]` <-> `[x]`) on the exact 1-based source `line_number`.
/// Works cleanly for top-level lists, nested lists, and blockquotes (`> - [ ]`).
pub fn toggle_task_at_line(raw: &str, line_number: usize) -> Option<String> {
    if line_number == 0 {
        return None;
    }
    let mut out = String::with_capacity(raw.len());
    let mut toggled = false;

    for (idx, line) in raw.split_inclusive('\n').enumerate() {
        if idx + 1 == line_number
            && let Some(caps) = TASK_LINE_RE.captures(line)
        {
            let state = caps.get(2).map(|m| m.as_str()).unwrap_or(" ");
            let next = if state == " " { "x" } else { " " };
            let m = caps.get(0).unwrap();
            out.push_str(caps.get(1).unwrap().as_str());
            out.push_str(next);
            out.push_str(caps.get(3).unwrap().as_str());
            out.push_str(&line[m.end()..]);
            toggled = true;
            continue;
        }
        out.push_str(line);
    }

    if toggled { Some(out) } else { None }
}

/// Word count and reading-time estimate for Obsidian-style status bar.
pub fn word_stats(body: &str) -> (usize, usize) {
    let words = body.split_whitespace().count();
    let minutes = (words / 220).max(1);
    (words, minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_blockquote_and_nested_task_by_exact_line() {
        let md = "---\ntitle: Demo\n---\n# Demo\n\n> - [ ] Quoted task\n- [ ] Normal task\n";
        let toggled = toggle_task_at_line(md, 6).unwrap();
        assert!(toggled.contains("> - [x] Quoted task\n- [ ] Normal task"));
    }

    #[test]
    fn html_blocks_comments_and_xss_urls_are_safely_sanitized_without_panic() {
        let lookup = HashMap::new();
        let visited = HashSet::new();
        let mut ec = 0usize;
        let body = "<!-- obsidian comment -->\n\n<details><summary>Open</summary>Hi</details>\n\n[Click](javascript:alert(1)) [VB](vbscript:msgbox) [Data](data:text/html,<script>1</script>) ![Img](javascript:alert(2))\n\n[Safe](https://example.com) [Mail](mailto:a@b.com)\n";
        let rendered = render_markdown_safe(None, "demo.md", body, None, 0, &lookup, &lookup, true, &visited, 0, "h-", None, &mut ec);
        assert!(!rendered.html.contains("obsidian comment"));
        assert!(!rendered.html.contains("javascript:"));
        assert!(!rendered.html.contains("vbscript:"));
        assert!(!rendered.html.contains("data:text/html"));
        assert!(rendered.html.contains("&lt;details&gt;"));
        assert!(rendered.html.contains("https://example.com"));
        assert!(rendered.html.contains("mailto:a@b.com"));
    }

    #[test]
    fn ast_skips_wikilinks_inside_inline_code_and_highlights_code_blocks() {
        let lookup = HashMap::from([("rust-notes".to_string(), "30-resources/rust-notes.md".to_string())]);
        let visited = HashSet::new();
        let mut ec = 0usize;
        let body = "Inline `[[rust-notes]]` stays code. Real [[rust-notes]] and ==important== and #rust.\n\n```rust\nfn main() { let x = 42; }\n```\n\n> [!NOTE]\n> Callout body\n\n> - [ ] Quoted check\n";
        let rendered = render_markdown_safe(None, "demo.md", body, None, 0, &lookup, &lookup, true, &visited, 0, "h-", None, &mut ec);
        assert!(rendered.html.contains("<code>[[rust-notes]]</code>"));
        assert!(rendered.html.contains(r#"href="/note?path=30%2Dresources%2Frust%2Dnotes%2Emd""#));
        assert!(rendered.html.contains("<mark>important</mark>"));
        assert!(rendered.html.contains("hl-kw"));
        assert!(rendered.html.contains("code-copy-btn"));
        assert!(rendered.html.contains("markdown-alert"));
        assert!(rendered.html.contains(r#"data-task-line="10""#));
    }

    #[test]
    fn resolves_relative_markdown_links_and_inline_math() {
        let lookup = HashMap::from([
            ("30-resources/b.md".to_string(), "30-resources/b.md".to_string()),
            ("30-resources/b".to_string(), "30-resources/b.md".to_string()),
        ]);
        let visited = HashSet::new();
        let mut ec = 0usize;
        let body = "See [Note B](b.md#Details), [same md](#Section%20A), [[#Section A]], [[#Section A|Jump]], [[#Missing Heading]], escaped \\$not math\\$, and inline $x^2 + \\alpha$.\n\n$$\nE = mc^2\n$$\n\n## Section A\n";
        let rendered = render_markdown_safe(
            None,
            "30-resources/a.md",
            body,
            None,
            0,
            &lookup,
            &lookup,
            true,
            &visited,
            0,
            "h-",
            None,
            &mut ec,
        );
        assert!(
            rendered
                .html
                .contains(r#"href="/note?path=30%2Dresources%2Fb%2Emd#h-details""#),
            "got: {}",
            rendered.html
        );
        assert!(rendered.html.contains(r##"href="#h-section-a">same md</a>"##));
        assert!(rendered.html.contains(r##"href="#h-section-a">Section A</a>"##));
        assert!(rendered.html.contains(r##"href="#h-section-a">Jump</a>"##));
        assert!(rendered.html.contains(r#"class="wikilink-unresolved""#));
        assert!(rendered.html.contains("escaped $not math$,"));
        assert!(rendered.html.contains("math-inline"));
        assert!(rendered.html.contains("math-display"));
        assert!(rendered.html.contains("E = mc<sup>2</sup>"));
        assert!(rendered.html.contains("<sup>2</sup>"));
        assert!(rendered.html.contains("α"));
    }

    #[test]
    fn inline_embed_uses_note_title_and_nested_repeated_embeds_have_unique_ids() {
        let dir = std::env::temp_dir().join(format!(
            "bitop-md-embed-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = Vault::open(&dir).unwrap();
        let _leaf = vault
            .create_note(
                "00-inbox/embed-leaf.md",
                "# Leaf Note\n\n## Shared Heading\nLeaf body.\n",
                None,
                false,
            )
            .unwrap();
        let _parent = vault
            .create_note(
                "00-inbox/embed-parent.md",
                "# Embedded Fancy Title\n\n## Shared Heading\nParent body.\n\n![[00-inbox/embed-leaf]]\n",
                None,
                false,
            )
            .unwrap();
        let host = vault
            .create_note(
                "00-inbox/embed-host.md",
                "# Host Note\n\n## Shared Heading\nInline ref: ![[00-inbox/embed-parent]] here.\n\n![[00-inbox/embed-parent]]\n\n![[00-inbox/embed-parent]]\n",
                None,
                false,
            )
            .unwrap();

        let rendered = render_note(&vault, &host);
        // Mid-sentence inline embed uses the real note title, NOT the raw path
        assert!(rendered.html.contains("↗ Embedded Fancy Title"));
        // Host + repeated parent + repeated nested leaf ALL get globally unique heading IDs!
        assert!(rendered.html.contains(r#"id="h-shared-heading""#));
        assert!(rendered.html.contains(r#"id="embed-1-h-shared-heading""#));
        assert!(rendered.html.contains(r#"id="embed-2-h-shared-heading""#));
        assert!(rendered.html.contains(r#"id="embed-3-h-shared-heading""#));
        assert!(rendered.html.contains(r#"id="embed-4-h-shared-heading""#));

        // Embedded canonical `#h-` links, `#fn-reference` ordinary heading, hyphenated footnotes (`[^long-label]`),
        // cross-note `target.md#h-section` (no doubled `#h-h-`), section embed out-of-section anchor fallback,
        // vault-absolute `/00-inbox/...md`, AND repeated embedded footnotes (`[^a]`) must all work cleanly!
        let _fn_child = vault
            .create_note(
                "00-inbox/fn-child.md",
                "# Child\n\n## [[some-note|Leaf]]\nAliased heading.\n\n## ==Shine==\nHighlighted heading.\n\n## Target\nSee [canon](#h-target), [outside](#h-other), [fnlink](#fn-b), [upperfn](#fn-%C3%89), note[^a], uni[^É], greek[^Σ], and german[^Straße].\n\n- [ ] Embedded child task\n\n## Café\nUnicode heading.\n\n## Other\nOutside section[^b].\n\n## First\n### [[missing-dup|Leaf]]\nFirst leaf.\n\n## Second\n### [[missing-dup|Leaf]]\nSecond leaf.\n\n## Dup\nFirst dup.\n\n## Dup\nSecond dup.\n\n[^a]: Footnote body.\n[^b]: Second footnote.\n[^é]: Unicode footnote body.\n[^ς]: Greek sigma footnote.\n[^STRASSE]: German eszett footnote.\n",
                None,
                false,
            )
            .unwrap();
        let fn_host = vault
            .create_note(
                "00-inbox/fn-host.md",
                "# Host\n\nSee [abs](/00-inbox/fn-child.md#h-target), [uni](fn-child.md#h-caf%C3%A9), [[../../../outside]], [esc](../../../outside.md), [fn heading](#fn-a-other), [long fn](#fn-long-label), [upper manual](#fn-%C3%89), ref[^a], ref2[^long-label], ref3[^é].\n\n## fn-a-other\nOrdinary heading.\n\n[^a]: Short footnote.\n[^long-label]: Long footnote.\n[^é]: Accent footnote.\n\n![[00-inbox/fn-child#Target]]\n\n- [ ] Host task below embed\n\n![[00-inbox/fn-child#Second > Leaf]]\n\n![[00-inbox/fn-child#Dup]]\n\n![[00-inbox/fn-child]]\n",
                None,
                false,
            )
            .unwrap();
        let rendered2 = render_note(&vault, &fn_host);
        // Cross-note `#h-target` and Unicode `#h-caf%C3%A9` MUST NOT double `#h-h-`!
        assert!(rendered2.html.contains(r#"href="/note?path=00%2Dinbox%2Ffn%2Dchild%2Emd#h-target""#));
        assert!(!rendered2.html.contains("#h-h-target"));
        assert!(rendered2.html.contains(r#"href="/note?path=00%2Dinbox%2Ffn%2Dchild%2Emd#h-caf"#));
        assert!(!rendered2.html.contains("#h-h-caf"));
        // Highlighted heading `## ==Shine==` renders `<mark>Shine</mark>` with real `id="h-shine"` (NOT `h--1`!)
        let child_rendered = render_note(&vault, &_fn_child);
        assert!(child_rendered.html.contains(r#"id="h-shine""#));
        assert!(child_rendered.headings.iter().any(|h| h.text == "Shine" && h.id == "#h-shine"));
        // Earlier `## [[some-note|Leaf]]` consumes `#h-leaf`, `First > [[missing-dup|Leaf]]` consumes `#h-leaf-1`,
        // so `![[fn-child#Second > Leaf]]` MUST anchor to `#h-leaf-2`!
        assert!(rendered2.html.contains(r#"href="/note?path=00%2Dinbox%2Ffn%2Dchild%2Emd#h-leaf-2""#));
        // Embedded checkbox stays `task-preview` (disabled), while Host task below embed gets `task-toggle` + exact `data-task-line` + accessible `aria-label`!
        assert!(rendered2.html.contains(r#"class="task-preview" aria-label="Task: Embedded child task""#));
        assert!(rendered2.html.contains(r#"class="task-toggle" data-task-line="14" aria-label="Toggle task: Host task below embed""#));
        // Both escaping wikilink AND escaping Markdown link render identical `wikilink-unresolved` + `#invalid-path`
        assert!(rendered2.html.matches(r##"class="wikilink-unresolved" href="#invalid-path" title="Invalid path (escapes vault root)""##).count() >= 2);
        // Hyphenated footnote `#fn-long-label` preserved, `#fn-a-other` normalizes to `#h-fn-a-other`,
        // AND case-variant manual `#fn-%C3%89` rewrites to canonical `#fn-%C3%A9` matching Comrak's `id="fn-%C3%A9"`!
        assert!(rendered2.html.contains(r##"href="#fn-long-label""##));
        assert!(rendered2.html.contains(r##"href="#h-fn-a-other""##));
        assert!(rendered2.html.contains(r#"id="fn-%C3%A9""#) || rendered2.html.contains(r#"id="fn-é""#));
        assert!(!rendered2.html.contains(r##"href="#fn-%C3%89""##));
        // Section embed `![[fn-child#Target]]`:
        // - `[canon](#h-target)` stays in embed
        // - `[outside](#h-other)` falls back to full note `#h-other`
        // - `[fnlink](#fn-b)` (unreferenced `[^b]` outside section) falls back to full note `#fn-b`
        // - standard `note[^a]`, Unicode `uni[^É]`, Greek `greek[^Σ]`/`[^ς]`, and German `german[^Straße]`/`[^STRASSE]`
        //   all carry over and render real scoped footnotes!
        assert!(rendered2.html.contains(r##"href="#embed-1-h-target""##));
        assert!(rendered2.html.contains(r#"href="/note?path=00%2Dinbox%2Ffn%2Dchild%2Emd#h-other""#));
        assert!(rendered2.html.contains(r#"href="/note?path=00%2Dinbox%2Ffn%2Dchild%2Emd#fn-b""#));
        assert!(rendered2.html.contains(r#"id="embed-1-fn-a""#));
        assert!(!rendered2.html.contains("note[^a]"));
        assert!(rendered2.html.contains("Unicode footnote body."));
        assert!(!rendered2.html.contains("uni[^É]"));
        assert!(rendered2.html.contains("Greek sigma footnote."));
        assert!(!rendered2.html.contains("greek[^Σ]"));
        assert!(rendered2.html.contains("German eszett footnote."));
        assert!(!rendered2.html.contains("german[^Straße]"));
        // Ambiguous section embed `![[fn-child#Dup]]` reports ambiguity instead of "not found"!
        assert!(rendered2.html.contains("is ambiguous in"));
        assert!(!rendered2.html.contains("Section <code>Dup</code> not found"));
        assert!(rendered2.html.contains(r##"href="#embed-4-h-target""##));
        assert!(rendered2.html.contains(r#"id="embed-4-fn-a""#));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
