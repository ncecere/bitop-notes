mod icons;
mod markdown;
mod styles;
mod tree;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bitop_core::{
    ActivityEntry, ListNotesFilter, Note, NoteSummary, ParaCategory, SearchHit, TagCount, Vault,
    VaultError,
};
use chrono::{DateTime, Days, Local, NaiveDate, Utc};
use percent_encoding::percent_decode_str;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use topcoat::{
    Result,
    context::{Cx, app_context},
    router::{
        Body, Layer, LayerFuture, Method, Next, Path, Router, StatusCode,
        content::{Css, Form, Js, Json},
        header::{CONTENT_TYPE, COOKIE, HOST, LOCATION, ORIGIN, SET_COOKIE},
        page, parse_query_params,
        request::{headers, method, uri},
        response::Response,
        route, to_bytes,
    },
    view::{BoxView, Child, Unescaped, View, ViewExt, component, view},
};

use crate::icons::*;
use crate::markdown::{
    RenderedHeading, encode_query_value, render_note, render_preview, toggle_task_at_line,
    word_stats,
};
use crate::styles::{APP_CSS, APP_JS, SW_JS};
use crate::tree::{FolderNode, SortOrder, build_folder_tree, collect_folder_paths};

const SESSION_COOKIE: &str = "bitop_session";
const SESSION_TTL: Duration = Duration::from_secs(60 * 60 * 24 * 14); // 14 days

#[derive(Default)]
struct SessionStore {
    sessions: Mutex<HashMap<String, Instant>>,
}

impl SessionStore {
    fn create(&self) -> String {
        let mut bytes = [0u8; 32];
        rand::rng().fill(&mut bytes);
        let mut token = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write;
            let _ = write!(&mut token, "{b:02x}");
        }
        let now = Instant::now();
        let mut guard = self.sessions.lock().expect("session lock poisoned");
        guard.retain(|_, exp| *exp > now);
        guard.insert(token.clone(), now + SESSION_TTL);
        token
    }

    fn verify(&self, token: &str) -> bool {
        let now = Instant::now();
        let mut guard = self.sessions.lock().expect("session lock poisoned");
        if let Some(exp) = guard.get_mut(token) {
            if *exp > now {
                *exp = now + SESSION_TTL;
                return true;
            }
            guard.remove(token);
        }
        false
    }

    fn revoke(&self, token: &str) {
        let mut guard = self.sessions.lock().expect("session lock poisoned");
        guard.remove(token);
    }
}

#[derive(Clone)]
struct WebState {
    vault: Arc<Vault>,
    api_token: Option<Arc<String>>,
    sessions: Arc<SessionStore>,
}

/// Build the Obsidian-style Topcoat web router mounted by `bitop-server`.
pub fn router(vault: Arc<Vault>, api_token: Option<String>) -> Router {
    let api_token = api_token.filter(|t| !t.is_empty()).map(Arc::new);

    Router::builder()
        .app_context(WebState {
            vault,
            api_token,
            sessions: Arc::new(SessionStore::default()),
        })
        .layer(SecurityAndAuthLayer)
        .route(app_css)
        .route(app_js)
        .route(app_sw_js)
        .route(app_icon_svg)
        .route(pwa_manifest)
        .route(serve_attachment)
        .page(login_page)
        .route(login_submit)
        .route(logout_submit)
        .route(home_route)
        .page(welcome_page)
        .page(browse_page)
        .page(search_page)
        .page(graph_page)
        .route(note_page)
        .page(edit_page)
        .route(edit_submit)
        .page(new_note_page)
        .route(new_note_submit)
        .route(capture_submit)
        .route(rename_submit)
        .route(archive_submit)
        .route(delete_submit)
        .route(daily_get)
        .route(daily_post)
        .page(activity_page)
        .page(trash_page)
        .route(trash_restore_submit)
        .route(trash_purge_submit)
        .route(trash_empty_submit)
        // Cookie-authenticated JSON helpers for seamless in-browser editing
        .route(web_save_json)
        .route(web_preview_json)
        .route(web_toggle_task_json)
        .route(web_notes_index_json)
        .route(web_graph_json)
        .route(web_upload_attachment)
        .route(web_update_frontmatter)
        .build()
}

struct SecurityAndAuthLayer;

impl Layer for SecurityAndAuthLayer {
    fn path(&self) -> Option<&Path> {
        None
    }

    fn handle<'a>(&'a self, cx: &'a Cx, body: Body, next: Next<'a>) -> LayerFuture<'a> {
        Box::pin(async move {
            // 1. CSRF defense on every state-changing request (even when no API token is set).
            if matches!(
                *method(cx),
                Method::POST | Method::PUT | Method::DELETE | Method::PATCH
            ) && !is_same_origin_request(cx)
            {
                return Ok(Response::builder()
                    .status(StatusCode::FORBIDDEN)
                    .header(CONTENT_TYPE, "text/plain; charset=utf-8")
                    .body(Body::from("cross-site request blocked"))?);
            }

            // 2. Authentication check when BITOP_API_TOKEN is configured.
            let state: &WebState = app_context(cx);
            let Some(ref expected_token) = state.api_token else {
                return next.run(cx, body).await;
            };

            let req_path = uri(cx).path();
            if req_path == "/login"
                || req_path == "/assets/app.css"
                || req_path == "/assets/app.js"
                || req_path == "/assets/icon.svg"
                || req_path == "/manifest.json"
                || req_path == "/sw.js"
            {
                return next.run(cx, body).await;
            }

            if is_authenticated(cx, state, expected_token) {
                let mut resp = next.run(cx, body).await?;
                if !resp.headers().contains_key("cache-control") {
                    resp.headers_mut().insert(
                        "cache-control",
                        topcoat::router::header::HeaderValue::from_static("private, no-store"),
                    );
                }
                return Ok(resp);
            }

            if req_path.starts_with("/_/") {
                return Ok(Response::builder()
                    .status(StatusCode::UNAUTHORIZED)
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"error":"unauthorized"}"#))?);
            }

            redirect("/login")
        })
    }
}

fn is_same_origin_request(cx: &Cx) -> bool {
    let hdrs = headers(cx);
    if let Some(sfs) = hdrs.get("sec-fetch-site").and_then(|v| v.to_str().ok())
        && !matches!(sfs, "same-origin" | "none")
    {
        return false;
    }
    if let Some(origin) = hdrs.get(ORIGIN).and_then(|v| v.to_str().ok()) {
        if origin == "null" {
            return false;
        }
        if let Some(host) = hdrs.get(HOST).and_then(|v| v.to_str().ok()) {
            let origin_authority = origin
                .strip_prefix("https://")
                .or_else(|| origin.strip_prefix("http://"))
                .unwrap_or(origin);
            if !origin_authority.eq_ignore_ascii_case(host) {
                return false;
            }
        }
    }
    true
}

fn extract_session_cookie(cx: &Cx) -> Option<String> {
    let cookie_hdr = headers(cx).get(COOKIE).and_then(|v| v.to_str().ok())?;
    for part in cookie_hdr.split(';') {
        if let Some((k, v)) = part.trim().split_once('=')
            && k.trim() == SESSION_COOKIE
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

fn is_https_request(cx: &Cx) -> bool {
    if uri(cx).scheme_str() == Some("https") {
        return true;
    }
    headers(cx)
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').next().unwrap_or("").trim().eq_ignore_ascii_case("https"))
}

fn is_authenticated(cx: &Cx, state: &WebState, expected_token: &str) -> bool {
    if let Some(cookie_val) = extract_session_cookie(cx)
        && state.sessions.verify(&cookie_val)
    {
        return true;
    }
    if let Some(auth_hdr) = headers(cx).get("authorization").and_then(|v| v.to_str().ok())
        && let Some(token) = auth_hdr.strip_prefix("Bearer ")
        && constant_time_eq(token.as_bytes(), expected_token.as_bytes())
    {
        return true;
    }
    false
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn redirect(location: &str) -> Result<Response> {
    Ok(Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(LOCATION, location)
        .body(Body::empty())?)
}

fn format_timestamp(ts: i64) -> String {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| ts.to_string())
}

fn category_label(cat: ParaCategory) -> &'static str {
    match cat {
        ParaCategory::Inbox => "Inbox",
        ParaCategory::Projects => "Projects",
        ParaCategory::Areas => "Areas",
        ParaCategory::Resources => "Resources",
        ParaCategory::Archive => "Archive",
        ParaCategory::Daily => "Daily",
        ParaCategory::People => "People",
    }
}

fn parse_category_slug(raw: &str) -> Option<ParaCategory> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "inbox" => Some(ParaCategory::Inbox),
        "projects" => Some(ParaCategory::Projects),
        "areas" => Some(ParaCategory::Areas),
        "resources" => Some(ParaCategory::Resources),
        "archive" => Some(ParaCategory::Archive),
        "daily" => Some(ParaCategory::Daily),
        "people" => Some(ParaCategory::People),
        _ => None,
    }
}

fn actor_class(actor: &str) -> &'static str {
    match actor {
        "mcp" => "actor-dot actor-mcp",
        "web" => "actor-dot actor-web",
        _ => "actor-dot actor-api",
    }
}

fn outline_class(level: u8) -> &'static str {
    match level {
        1 => "inspector-link",
        2 => "inspector-link outline-h2",
        3 => "inspector-link outline-h3",
        _ => "inspector-link outline-h4",
    }
}

async fn run_vault<F, T>(f: F) -> std::result::Result<T, VaultError>
where
    F: FnOnce() -> std::result::Result<T, VaultError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| VaultError::InvalidArgument(format!("worker failed: {e}")))?
}

struct WorkspaceShell {
    page_title: String,
    vault_name: String,
    active_ribbon: String,
    active_path: Option<String>,
    sort_order: SortOrder,
    starred_notes: Vec<NoteSummary>,
    folders: Vec<FolderNode>,
    folder_paths: Vec<String>,
    note_total: usize,
    trash_count: usize,
    tags: Vec<TagCount>,
    recent_activity: Vec<ActivityEntry>,
    active_note: Option<Note>,
    outline: Vec<RenderedHeading>,
    unlinked_mentions: Vec<SearchHit>,
    is_edit_mode: bool,
    auth_enabled: bool,
    status_left: String,
    status_right: String,
}

#[derive(Deserialize, Default)]
struct SortQuery {
    sort: Option<String>,
}

async fn load_workspace(
    cx: &Cx,
    page_title: impl Into<String>,
    active_ribbon: impl Into<String>,
    active_note: Option<Note>,
    outline: Vec<RenderedHeading>,
    is_edit_mode: bool,
) -> WorkspaceShell {
    let sort_q: SortQuery = parse_query_params(cx).unwrap_or_default();
    let sort_order = match sort_q.sort.as_deref() {
        Some("modified") => SortOrder::Modified,
        _ => SortOrder::Name,
    };

    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let active_path = active_note.as_ref().map(|n| n.path.clone());
    let active_path_clone = active_path.clone();

    let (all_notes, tags, recent_activity, trash_count, unlinked_mentions) = run_vault(move || {
        let notes = vault.list_all_notes_unbounded()?;
        let tags = vault.list_tags()?;
        let activity = vault.list_activity(8)?;
        let trash_len = vault.list_trash().map(|t| t.len()).unwrap_or(0);
        let unlinked = match active_path_clone.as_deref() {
            Some(p) => vault.find_unlinked_mentions(p, 8).unwrap_or_default(),
            None => Vec::new(),
        };
        Ok((notes, tags, activity, trash_len, unlinked))
    })
    .await
    .unwrap_or_default();

    let note_total = all_notes.len();
    let starred_notes: Vec<NoteSummary> = all_notes.iter().filter(|n| n.starred).cloned().collect();
    let folders = build_folder_tree(
        &all_notes,
        &state.vault.config().para,
        active_path.as_deref(),
        sort_order,
    );
    let folder_paths = collect_folder_paths(&folders);

    let (status_left, status_right) = if let Some(ref note) = active_note {
        let (words, mins) = word_stats(&note.body);
        (
            format!("{words} words · {mins} min read"),
            if is_edit_mode {
                "Autosave on".to_string()
            } else {
                "Reading view".to_string()
            },
        )
    } else {
        (
            format!("{note_total} notes · {} tags", tags.len()),
            "Synced".to_string(),
        )
    };

    WorkspaceShell {
        page_title: page_title.into(),
        vault_name: state.vault.config().name.clone(),
        active_ribbon: active_ribbon.into(),
        active_path,
        sort_order,
        starred_notes,
        folders,
        folder_paths,
        note_total,
        trash_count,
        tags,
        recent_activity,
        active_note,
        outline,
        unlinked_mentions,
        is_edit_mode,
        auth_enabled: state.api_token.is_some(),
        status_left,
        status_right,
    }
}

/// Recursive folder tree component for true nested folder rendering in the file explorer.
#[component]
async fn folder_branch(
    node: FolderNode,
    active_path: Option<String>,
) -> Result<BoxView<'_>> {
    let folder_path = node.path;
    let folder_name = node.name;
    let sub_folders = node.folders;
    let notes = node.notes;
    let total_notes = node.total_notes;
    let default_open = node.default_open;

    Ok(view! {
        <details
            class="tree-folder"
            data-folder-path=(folder_path.as_str())
            if default_open {
                open="open"
            }
        >
            <summary>
                <span class="tree-chevron">(Unescaped::new_unchecked(ICON_CHEVRON))</span>
                <span class="tree-folder-name">(folder_name.as_str())</span>
                <span class="tree-folder-right">
                    <a
                        class="tree-add"
                        title=(format!("New note in {}", folder_name))
                        href=(format!("/new?folder={}", encode_query_value(&folder_path)))
                    >
                        (Unescaped::new_unchecked(ICON_PLUS))
                    </a>
                    <span class="tree-count">(total_notes)</span>
                </span>
            </summary>
            <div class="tree-branch">
                for sub in sub_folders {
                    folder_branch(node: sub, active_path: active_path.clone())
                }
                <ul class="tree-files">
                    if notes.is_empty() && total_notes == 0 {
                        <li class="tree-empty">"Empty"</li>
                    } else {
                        for n in &notes {
                            <li class="tree-file" data-tree-file=(format!("{} {}", n.title, n.path))>
                                <a
                                    href=(format!("/note?path={}", encode_query_value(&n.path)))
                                    class=(if active_path.as_deref() == Some(n.path.as_str()) { "active" } else { "" })
                                    title=(n.path.as_str())
                                >
                                    (Unescaped::new_unchecked(ICON_FILE))
                                    <span style="overflow:hidden;text-overflow:ellipsis">(n.title.as_str())</span>
                                </a>
                            </li>
                        }
                    }
                </ul>
            </div>
        </details>
    }
    .boxed())
}

#[component]
async fn obsidian_shell(ws: WorkspaceShell, #[default] child: Child<'_>) -> Result<impl View> {
    let doc_title = format!("{} — {}", ws.page_title, ws.vault_name);
    let active_ribbon = ws.active_ribbon;
    let active_path = ws.active_path;
    let starred_notes = ws.starred_notes;
    let folders = ws.folders;
    let tags_total = ws.tags.len();
    let tags_capped: Vec<TagCount> = ws.tags.into_iter().take(24).collect();
    let recent_activity = ws.recent_activity;
    let active_note = ws.active_note;
    let outline = ws.outline;
    let unlinked_mentions = ws.unlinked_mentions;
    let is_edit_mode = ws.is_edit_mode;
    let auth_enabled = ws.auth_enabled;
    let vault_name = ws.vault_name;
    let note_total = ws.note_total;
    let trash_count = ws.trash_count;
    let status_left = ws.status_left;
    let status_right = ws.status_right;
    let next_sort_href = match ws.sort_order {
        SortOrder::Name => "?sort=modified",
        SortOrder::Modified => "?sort=name",
    };
    let sort_title = match ws.sort_order {
        SortOrder::Name => "Sorted A–Z (click for recently modified)",
        SortOrder::Modified => "Sorted by modified (click for A–Z)",
    };

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8" />
                <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover" />
                <meta name="theme-color" content="#1e1e1e" />
                <meta name="apple-mobile-web-app-capable" content="yes" />
                <meta name="apple-mobile-web-app-title" content="bitop-notes" />
                <link rel="manifest" href="/manifest.json" />
                <link rel="icon" type="image/svg+xml" href="/assets/icon.svg" />
                <link rel="apple-touch-icon" href="/assets/icon.svg" />
                <title>(doc_title)</title>
                <link rel="stylesheet" href="/assets/app.css?v=24" />
            </head>
            <body>
                <a class="skip-link" href="#main-content">"Skip to content"</a>
                <div id="drawer-backdrop" class="drawer-backdrop"></div>
                <div id="toast" class="toast" role="status" aria-live="polite"></div>

                // Hidden POST form so Daily Note uses the browser's local YYYY-MM-DD (never UTC, never GET-mutating)
                <form id="daily-post-form" method="post" action="/daily" style="display:none">
                    <input type="hidden" name="date" value="" />
                </form>

                <div class="workspace">
                    // 1. Far-left Obsidian Ribbon
                    <nav class="ribbon" aria-label="Workspace actions">
                        <button class="ribbon-btn" type="button" title="Quick Switcher" aria-label="Quick Switcher" data-open-switcher="1">
                            (Unescaped::new_unchecked(ICON_SEARCH))
                        </button>
                        <a
                            href="/new"
                            title="New Note"
                            aria-label="New Note"
                            class=(if active_ribbon == "new" { "ribbon-btn active" } else { "ribbon-btn" })
                        >
                            (Unescaped::new_unchecked(ICON_PLUS))
                        </a>
                        <button class="ribbon-btn" type="button" title="Quick Capture to Inbox" aria-label="Quick Capture to Inbox" data-open-capture="1">
                            (Unescaped::new_unchecked(ICON_ZAP))
                        </button>
                        <button
                            type="button"
                            title="Today's Daily Note (local date)"
                            aria-label="Today's Daily Note"
                            data-open-daily="1"
                            class=(if active_ribbon == "daily" { "ribbon-btn active" } else { "ribbon-btn" })
                        >
                            (Unescaped::new_unchecked(ICON_CALENDAR))
                        </button>
                        <a
                            href="/graph"
                            title="Vault Graph View"
                            aria-label="Vault Graph View"
                            class=(if active_ribbon == "graph" { "ribbon-btn active" } else { "ribbon-btn" })
                        >
                            (Unescaped::new_unchecked(ICON_GRAPH))
                        </a>
                        <a
                            href="/browse?category=inbox"
                            title="Inbox"
                            aria-label="Inbox"
                            class=(if active_ribbon == "inbox" { "ribbon-btn active" } else { "ribbon-btn" })
                        >
                            (Unescaped::new_unchecked(ICON_INBOX))
                        </a>
                        <a
                            href="/browse?category=people"
                            title="People"
                            aria-label="People"
                            class=(if active_ribbon == "people" { "ribbon-btn active" } else { "ribbon-btn" })
                        >
                            (Unescaped::new_unchecked(ICON_PEOPLE))
                        </a>
                        <a
                            href="/activity"
                            title="Agent & User Activity"
                            aria-label="Agent and User Activity"
                            class=(if active_ribbon == "activity" { "ribbon-btn active" } else { "ribbon-btn" })
                        >
                            (Unescaped::new_unchecked(ICON_ACTIVITY))
                        </a>

                        <div class="ribbon-spacer"></div>

                        <button class="ribbon-btn" type="button" title="Toggle Dark / Light theme" aria-label="Toggle Dark or Light theme" data-toggle-theme="1">
                            (Unescaped::new_unchecked(ICON_THEME))
                        </button>
                        <a
                            href="/trash"
                            title=(format!("Trash ({trash_count})"))
                            aria-label=(format!("Trash ({trash_count})"))
                            class=(if active_ribbon == "trash" { "ribbon-btn active" } else { "ribbon-btn" })
                        >
                            (Unescaped::new_unchecked(ICON_TRASH))
                        </a>
                        <button class="ribbon-btn" type="button" title="Toggle right inspector" aria-label="Toggle right inspector" data-toggle-inspector="1">
                            (Unescaped::new_unchecked(ICON_INSPECTOR))
                        </button>
                        if auth_enabled {
                            <form method="post" action="/logout" style="margin:0">
                                <button class="ribbon-btn" type="submit" title="Sign out" aria-label="Sign out">
                                    (Unescaped::new_unchecked(ICON_LOGOUT))
                                </button>
                            </form>
                        }
                    </nav>

                    // 2. Left File Explorer (Starred bookmarks + true recursive PARA folder tree)
                    <aside class="explorer" aria-label="File explorer">
                        <div class="explorer-header">
                            <a class="vault-name" href="/welcome" style="color:var(--text-strong);text-decoration:none">
                                <span class="vault-dot"></span>
                                (vault_name.as_str())
                            </a>
                            <div class="explorer-actions">
                                <a class="icon-btn" href=(next_sort_href) title=(sort_title) aria-label=(sort_title)>
                                    (Unescaped::new_unchecked(ICON_SORT))
                                </a>
                                <a class="icon-btn" href="/new" title="New note" aria-label="New note">
                                    (Unescaped::new_unchecked(ICON_PLUS))
                                </a>
                                <button class="icon-btn" type="button" title="Quick Switcher" aria-label="Quick Switcher" data-open-switcher="1">
                                    (Unescaped::new_unchecked(ICON_SEARCH))
                                </button>
                            </div>
                        </div>

                        <div class="explorer-filter">
                            <input
                                id="tree-filter"
                                class="filter-input"
                                type="search"
                                placeholder="Filter files…"
                                aria-label="Filter files"
                            />
                        </div>

                        <div class="tree-scroll">
                            if !starred_notes.is_empty() {
                                <div class="starred-section">
                                    <div class="starred-label">
                                        (Unescaped::new_unchecked(ICON_STAR_FILLED))
                                        <span>"Starred"</span>
                                    </div>
                                    <ul class="tree-files">
                                        for s in &starred_notes {
                                            <li class="tree-file" data-tree-file=(format!("{} {}", s.title, s.path))>
                                                <a
                                                    href=(format!("/note?path={}", encode_query_value(&s.path)))
                                                    class=(if active_path.as_deref() == Some(s.path.as_str()) { "active" } else { "" })
                                                    title=(s.path.as_str())
                                                >
                                                    (Unescaped::new_unchecked(ICON_FILE))
                                                    <span style="overflow:hidden;text-overflow:ellipsis">(s.title.as_str())</span>
                                                </a>
                                            </li>
                                        }
                                    </ul>
                                </div>
                            }
                            for group in folders {
                                folder_branch(node: group, active_path: active_path.clone())
                            }
                        </div>

                        <div class="explorer-footer">
                            <span>(note_total) " notes"</span>
                            <div style="display:flex;gap:0.6rem">
                                <a href="/graph" style="color:var(--text-muted)">"Graph"</a>
                                <a href="/trash" style="color:var(--text-muted)">"Trash" if trash_count > 0 { " (" (trash_count) ")" }</a>
                                <a href="/search" style="color:var(--text-muted)">"Search"</a>
                            </div>
                        </div>
                    </aside>

                    // 3. Center Reading / Writing Canvas
                    <main id="main-content" class="canvas-pane" tabindex="-1">
                        (child)
                        <footer class="status-bar">
                            <div class="status-group">
                                <span id="status-words">(status_left)</span>
                            </div>
                            <div class="status-group">
                                <span><kbd data-mod-key="K">"⌘K"</kbd> " Switch · " <kbd data-mod-key="J">"⌘J"</kbd> " Capture"</span>
                                <span>(status_right)</span>
                            </div>
                        </footer>
                    </main>

                    // 4. Right Inspector (also slides in as a drawer on <=1120px & mobile!)
                    <aside class="inspector" aria-label="Note inspector">
                        <div class="inspector-head-mobile">
                            <span>"Inspector"</span>
                            <button class="icon-btn" type="button" data-close-inspector="1" aria-label="Close inspector">"✕"</button>
                        </div>

                        if let Some(ref note) = active_note {
                            <div class="inspector-section">
                                <h2 class="inspector-title">
                                    <span>"Outline"</span>
                                    <span>(outline.len())</span>
                                </h2>
                                if outline.is_empty() {
                                    <div style="color:var(--text-muted);font-size:0.78rem">"No headings"</div>
                                } else {
                                    <ul class="inspector-list">
                                        for h in &outline {
                                            <li>
                                                if is_edit_mode {
                                                    <a class=(outline_class(h.level)) href=(h.id.as_str()) data-heading-line=(h.line.to_string())>
                                                        (h.text.as_str())
                                                    </a>
                                                } else {
                                                    <a class=(outline_class(h.level)) href=(h.id.as_str())>
                                                        (h.text.as_str())
                                                    </a>
                                                }
                                            </li>
                                        }
                                    </ul>
                                }
                            </div>

                            <div class="inspector-section">
                                <h2 class="inspector-title">
                                    <span>"Backlinks"</span>
                                    <span>(note.backlinks.len())</span>
                                </h2>
                                if note.backlinks.is_empty() {
                                    <div style="color:var(--text-muted);font-size:0.78rem">"No linked mentions"</div>
                                } else {
                                    <ul class="inspector-list">
                                        for bl in &note.backlinks {
                                            <li>
                                                <a class="inspector-link" href=(format!("/note?path={}", encode_query_value(&bl.source_path))) title=(bl.source_path.as_str())>
                                                    (bl.source_title.as_str())
                                                </a>
                                            </li>
                                        }
                                    </ul>
                                }
                            </div>

                            if !unlinked_mentions.is_empty() {
                                <div class="inspector-section">
                                    <h2 class="inspector-title">
                                        <span>"Unlinked Mentions"</span>
                                        <span>(unlinked_mentions.len())</span>
                                    </h2>
                                    <ul class="inspector-list">
                                        for m in &unlinked_mentions {
                                            <li>
                                                <a class="inspector-link" href=(format!("/note?path={}", encode_query_value(&m.path))) title=(m.path.as_str())>
                                                    (m.title.as_str())
                                                </a>
                                            </li>
                                        }
                                    </ul>
                                </div>
                            }

                            if !note.outgoing_links.is_empty() {
                                <div class="inspector-section">
                                    <h2 class="inspector-title">
                                        <span>"Outgoing Links"</span>
                                        <span>(note.outgoing_links.len())</span>
                                    </h2>
                                    <ul class="inspector-list">
                                        for link in &note.outgoing_links {
                                            <li>
                                                if let Some(ref target) = link.target_path {
                                                    <a class="inspector-link" href=(format!("/note?path={}", encode_query_value(target)))>
                                                        (link.alias.as_deref().unwrap_or(&link.target_raw))
                                                    </a>
                                                } else if link.target_raw.contains("..") {
                                                    <span class="inspector-link" style="color:var(--text-faint);cursor:not-allowed" title="Invalid relative link (escapes vault root)">
                                                        (link.alias.as_deref().unwrap_or(&link.target_raw)) " (invalid)"
                                                    </span>
                                                } else {
                                                    <a class="inspector-link" style="color:var(--text-faint)" href=(format!("/new?path={}", encode_query_value(&link.target_raw)))>
                                                        (link.alias.as_deref().unwrap_or(&link.target_raw)) " +"
                                                    </a>
                                                }
                                            </li>
                                        }
                                    </ul>
                                </div>
                            }
                        }

                        <div class="inspector-section">
                            <h2 class="inspector-title">
                                <span>"Tags"</span>
                                <a href="/browse" style="font-size:0.72rem;text-transform:none;letter-spacing:0">(tags_total)</a>
                            </h2>
                            if tags_capped.is_empty() {
                                <div style="color:var(--text-muted);font-size:0.78rem">"No tags yet"</div>
                            } else {
                                <div style="display:flex;flex-wrap:wrap;gap:0.32rem">
                                    for t in &tags_capped {
                                        <a class="tag-pill" href=(format!("/browse?tag={}", encode_query_value(&t.tag)))>
                                            "#" (t.tag.as_str())
                                        </a>
                                    }
                                </div>
                            }
                        </div>

                        <div class="inspector-section">
                            <h2 class="inspector-title">
                                <span>"Recent Activity"</span>
                                <a href="/activity" style="font-size:0.72rem;text-transform:none;letter-spacing:0">"All"</a>
                            </h2>
                            if recent_activity.is_empty() {
                                <div style="color:var(--text-muted);font-size:0.78rem">"No edits logged yet"</div>
                            } else {
                                for item in &recent_activity {
                                    <div class="activity-row">
                                        <div style="display:flex;align-items:center;gap:0.35rem">
                                            <span class=(actor_class(&item.actor))>(item.actor.as_str())</span>
                                            <span style="color:var(--text-muted);font-size:0.72rem">(format_timestamp(item.timestamp))</span>
                                        </div>
                                        if item.action != "delete_note" && let Some(ref p) = item.path {
                                            <a style="color:var(--text);font-size:0.79rem;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" href=(format!("/note?path={}", encode_query_value(p)))>
                                                (item.summary.as_str())
                                            </a>
                                        } else {
                                            <span style="color:var(--text-muted);font-size:0.79rem;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">(item.summary.as_str())</span>
                                        }
                                    </div>
                                }
                            }
                        </div>
                    </aside>
                </div>

                // Mobile bottom navigation bar (44px+ touch targets)
                <nav class="mobile-bar" aria-label="Mobile navigation">
                    <button type="button" data-toggle-drawer="1">
                        (Unescaped::new_unchecked(ICON_SIDEBAR))
                        <span>"Files"</span>
                    </button>
                    <button type="button" data-open-switcher="1">
                        (Unescaped::new_unchecked(ICON_SEARCH))
                        <span>"Search"</span>
                    </button>
                    <button type="button" data-open-capture="1">
                        (Unescaped::new_unchecked(ICON_ZAP))
                        <span>"Capture"</span>
                    </button>
                    <button type="button" data-open-daily="1">
                        (Unescaped::new_unchecked(ICON_CALENDAR))
                        <span>"Daily"</span>
                    </button>
                    <button type="button" data-toggle-inspector="1">
                        (Unescaped::new_unchecked(ICON_INSPECTOR))
                        <span>"Outline"</span>
                    </button>
                </nav>

                // Quick Switcher Modal (lazy-loaded via /_/notes-index, fuzzy scored, arrow-key nav)
                <dialog id="quick-switcher" class="modal">
                    <input
                        id="switcher-input"
                        class="switcher-input"
                        type="search"
                        placeholder="Jump to note, create new, or Shift+Enter for full-text search…"
                        autocomplete="off"
                    />
                    <ul id="switcher-list" class="switcher-list"></ul>
                    <div class="switcher-hint">
                        <span><kbd>"↑↓"</kbd> " navigate · " <kbd>"Enter"</kbd> " open · " <kbd>"Shift+Enter"</kbd> " FTS5 search"</span>
                        <span><kbd>"Esc"</kbd> " close"</span>
                    </div>
                </dialog>

                // Quick Capture to Inbox Modal
                <dialog id="quick-capture" class="modal">
                    <div class="modal-head">
                        <span>"Quick Capture → 00-inbox"</span>
                        <button class="icon-btn" type="button" data-close-modal="1" aria-label="Close">"✕"</button>
                    </div>
                    <form class="modal-body" method="post" action="/capture">
                        <div>
                            <label class="field-label" for="qc-title">"Title"</label>
                            <input id="qc-title" class="inline-input" type="text" name="title" placeholder="Note title…" required="required" />
                        </div>
                        <div>
                            <label class="field-label" for="qc-tags">"Tags (optional, comma-separated)"</label>
                            <input id="qc-tags" class="inline-input" type="text" name="tags" placeholder="idea, k8s, todo" />
                        </div>
                        <div>
                            <label class="field-label" for="qc-body">"Markdown"</label>
                            <textarea id="qc-body" class="inline-input mono" name="content" rows="5" placeholder="Jot a thought or [[wikilink]]…"></textarea>
                        </div>
                        <div style="display:flex;justify-content:flex-end;gap:0.4rem">
                            <button class="icon-btn" type="button" data-close-modal="1">"Cancel"</button>
                            <button class="icon-btn primary" type="submit">"Save to Inbox"</button>
                        </div>
                    </form>
                </dialog>

                <script src="/assets/app.js?v=24"></script>
            </body>
        </html>
    })
}

#[route(GET "/assets/app.css")]
async fn app_css() -> Result<Css<&'static str>> {
    Ok(Css(APP_CSS))
}

#[route(GET "/assets/app.js")]
async fn app_js() -> Result<Js<&'static str>> {
    Ok(Js(APP_JS))
}

#[route(GET "/sw.js")]
async fn app_sw_js() -> Result<Response> {
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/javascript; charset=utf-8")
        .header("cache-control", "no-cache")
        .header("service-worker-allowed", "/")
        .body(Body::from(SW_JS))?)
}

#[route(GET "/assets/icon.svg")]
async fn app_icon_svg() -> Result<Response> {
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "image/svg+xml")
        .body(Body::from(APP_ICON_SVG))?)
}

#[route(GET "/manifest.json")]
async fn pwa_manifest() -> Result<Response> {
    let manifest = serde_json::json!({
        "name": "bitop-notes",
        "short_name": "bitop-notes",
        "start_url": "/",
        "display": "standalone",
        "background_color": "#1e1e1e",
        "theme_color": "#1e1e1e",
        "icons": [
            { "src": "/assets/icon.svg", "sizes": "any", "type": "image/svg+xml" }
        ]
    });
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/manifest+json")
        .body(Body::from(manifest.to_string()))?)
}

#[route(GET "/attachments/{*path}")]
async fn serve_attachment(cx: &Cx) -> Result<Response> {
    let raw_rel = uri(cx)
        .path()
        .strip_prefix("/attachments/")
        .unwrap_or("");
    let decoded = percent_decode_str(raw_rel).decode_utf8_lossy().into_owned();
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    match run_vault(move || vault.read_attachment(&decoded)).await {
        Ok((bytes, mime)) => Ok(Response::builder()
            .status(StatusCode::OK)
            .header(CONTENT_TYPE, mime)
            .header("cache-control", "private, max-age=3600")
            .body(Body::from(bytes))?),
        Err(_) => Ok(Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::from("attachment not found"))?),
    }
}

#[derive(Deserialize, Default)]
struct LoginQuery {
    err: Option<String>,
}

#[page("/login")]
async fn login_page(cx: &Cx) -> Result<impl View> {
    let q: LoginQuery = parse_query_params(cx).unwrap_or_default();
    let has_error = q.err.is_some();

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8" />
                <meta name="viewport" content="width=device-width, initial-scale=1" />
                <meta name="theme-color" content="#1e1e1e" />
                <title>"Unlock Vault — bitop-notes"</title>
                <link rel="stylesheet" href="/assets/app.css?v=24" />
            </head>
            <body>
                <div class="login-shell">
                    <div class="login-box">
                        <div class="vault-name" style="font-size:1.05rem;margin-bottom:0.45rem">
                            <span class="vault-dot"></span>
                            "bitop-notes"
                        </div>
                        <p style="color:var(--text-muted);margin:0 0 1rem 0;font-size:0.86rem">
                            "Enter your vault token to open your notes."
                        </p>
                        if has_error {
                            <div class="notice notice-error">"Invalid access token."</div>
                        }
                        <form style="display:flex;flex-direction:column;gap:0.75rem" method="post" action="/login">
                            <div>
                                <label class="field-label" for="token">"Access Token"</label>
                                <input
                                    id="token"
                                    class="inline-input"
                                    type="password"
                                    name="token"
                                    autocomplete="current-password"
                                    required="required"
                                    autofocus="autofocus"
                                />
                            </div>
                            <button class="icon-btn primary" style="height:38px;width:100%" type="submit">"Unlock Vault"</button>
                        </form>
                    </div>
                </div>
            </body>
        </html>
    })
}

#[derive(Deserialize)]
struct LoginForm {
    token: String,
}

#[route(POST "/login")]
async fn login_submit(cx: &Cx, Form(form): Form<LoginForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let Some(ref expected) = state.api_token else {
        return redirect("/");
    };

    if !constant_time_eq(form.token.trim().as_bytes(), expected.as_bytes()) {
        return redirect("/login?err=1");
    }

    let session_id = state.sessions.create();
    let secure_attr = if is_https_request(cx) { "; Secure" } else { "" };
    let cookie = format!(
        "{SESSION_COOKIE}={session_id}; Path=/; HttpOnly; SameSite=Lax; Max-Age=1209600{secure_attr}"
    );
    Ok(Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(SET_COOKIE, cookie)
        .header(LOCATION, "/")
        .body(Body::empty())?)
}

#[route(POST "/logout")]
async fn logout_submit(cx: &Cx) -> Result<Response> {
    let state: &WebState = app_context(cx);
    if let Some(cookie_val) = extract_session_cookie(cx) {
        state.sessions.revoke(&cookie_val);
    }
    let secure_attr = if is_https_request(cx) { "; Secure" } else { "" };
    let cookie = format!(
        "{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure_attr}"
    );
    Ok(Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(SET_COOKIE, cookie)
        .header(LOCATION, "/login")
        .body(Body::empty())?)
}

/// Root route opens your most recently modified note (like Obsidian) or `/welcome` if empty.
#[route(GET "/")]
async fn home_route(cx: &Cx) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let latest = run_vault(move || {
        vault.list_notes(&ListNotesFilter {
            limit: Some(1),
            ..Default::default()
        })
    })
    .await
    .ok()
    .and_then(|mut list| if list.is_empty() { None } else { Some(list.remove(0)) });

    match latest {
        Some(note) => redirect(&format!("/note?path={}", encode_query_value(&note.path))),
        None => redirect("/welcome"),
    }
}

#[derive(Deserialize, Default)]
struct WelcomeQuery {
    trashed: Option<String>,
    err: Option<String>,
}

#[page("/welcome")]
async fn welcome_page(cx: &Cx) -> Result<impl View> {
    let q: WelcomeQuery = parse_query_params(cx).unwrap_or_default();
    let trashed_path = q.trashed;
    let err_msg = q.err;

    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let recent = run_vault(move || {
        vault.list_notes(&ListNotesFilter {
            limit: Some(8),
            ..Default::default()
        })
    })
    .await
    .unwrap_or_default();

    let ws = load_workspace(cx, "Welcome", "home", None, Vec::new(), false).await;

    Ok(view! {
        obsidian_shell(
            ws: ws,
            <div class="pane-bar">
                <div class="breadcrumb">
                    <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files">
                        (Unescaped::new_unchecked(ICON_SIDEBAR))
                    </button>
                    <span class="breadcrumb-title">"Vault"</span>
                </div>
                <div class="pane-actions">
                    <a class="icon-btn primary" href="/new">
                        (Unescaped::new_unchecked(ICON_PLUS))
                        <span>"New Note"</span>
                    </a>
                </div>
            </div>
            <div class="canvas-scroll">
                <div class="page-measure" style="padding-top:1.5rem">
                    if let Some(ref tp) = trashed_path {
                        <div class="notice notice-ok">
                            <span>"Moved note to trash."</span>
                            <form method="post" action="/trash/restore" style="margin:0">
                                <input type="hidden" name="trash_path" value=(tp.as_str()) />
                                <button class="icon-btn primary" type="submit">
                                    (Unescaped::new_unchecked(ICON_ROTATE))
                                    <span>"Undo"</span>
                                </button>
                            </form>
                        </div>
                    }
                    if let Some(ref em) = err_msg {
                        <div class="notice notice-error">(em.as_str())</div>
                    }
                    <h1 class="doc-title" style="font-size:1.65rem">"No note open"</h1>
                    <p style="color:var(--text-muted);margin:0 0 1.4rem 0">
                        "Pick a file from the explorer, press " <kbd data-mod-key="K">"⌘K"</kbd> " to jump to any note, or start writing."
                    </p>
                    <div style="display:flex;flex-wrap:wrap;gap:0.5rem;margin-bottom:2rem">
                        <a class="icon-btn primary" style="height:36px;padding:0 0.9rem" href="/new">
                            (Unescaped::new_unchecked(ICON_PLUS))
                            <span>"Create new note"</span>
                        </a>
                        <button class="icon-btn" style="height:36px;border:1px solid var(--border);padding:0 0.9rem" type="button" data-open-daily="1">
                            (Unescaped::new_unchecked(ICON_CALENDAR))
                            <span>"Today's daily note"</span>
                        </button>
                        <button class="icon-btn" style="height:36px;border:1px solid var(--border);padding:0 0.9rem" type="button" data-open-capture="1">
                            (Unescaped::new_unchecked(ICON_ZAP))
                            <span>"Quick capture"</span>
                        </button>
                    </div>

                    if !recent.is_empty() {
                        <div class="inspector-title" style="margin-bottom:0.55rem">"Recent Notes"</div>
                        <ul class="inspector-list">
                            for n in &recent {
                                <li style="border-bottom:1px solid var(--border-subtle);padding:0.48rem 0">
                                    <a style="color:var(--text-strong);font-weight:550;display:flex;justify-content:space-between;gap:1rem" href=(format!("/note?path={}", encode_query_value(&n.path)))>
                                        <span>(n.title.as_str())</span>
                                        <span class="mono" style="color:var(--text-muted);font-size:0.78rem">(n.path.as_str())</span>
                                    </a>
                                </li>
                            }
                        </ul>
                    }
                </div>
            </div>
        )
    })
}

#[derive(Deserialize, Default)]
struct PathQuery {
    path: Option<String>,
    err: Option<String>,
}

fn daily_prev_next(path: &str, daily_folder: &str) -> Option<(String, String)> {
    let prefix = if daily_folder.is_empty() {
        String::new()
    } else {
        format!("{}/", daily_folder.trim_matches('/'))
    };
    let rest = path.strip_prefix(&prefix)?;
    let stem = rest.strip_suffix(".md")?;
    let date = NaiveDate::parse_from_str(stem, "%Y-%m-%d").ok()?;
    let prev = date.checked_sub_days(Days::new(1))?.format("%Y-%m-%d").to_string();
    let next = date.checked_add_days(Days::new(1))?.format("%Y-%m-%d").to_string();
    Some((prev, next))
}

#[route(GET "/note")]
async fn note_page(cx: &Cx) -> Result<Response> {
    let q: PathQuery = parse_query_params(cx).unwrap_or_default();
    let path = q.path.unwrap_or_default();
    let err_banner = q.err;
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path_clone = path.clone();

    let loaded = run_vault(move || {
        let note = vault.read_note(&path_clone)?;
        let rendered = render_note(&vault, &note);
        Ok((note, rendered))
    })
    .await;

    let status = if loaded.is_ok() {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };

    let (title, active_ribbon, active_note_for_ws, outline) = match &loaded {
        Ok((note, rendered)) => {
            let ribbon = match state.vault.config().para.classify_path(&note.path) {
                Some(ParaCategory::Daily) => "daily",
                Some(ParaCategory::Inbox) => "inbox",
                Some(ParaCategory::People) => "people",
                _ => "note",
            };
            (
                note.title.clone(),
                ribbon.to_string(),
                Some(note.clone()),
                rendered.headings.clone(),
            )
        }
        Err(_) => ("Not Found".to_string(), "note".to_string(), None, Vec::new()),
    };

    let ws = load_workspace(cx, title, active_ribbon, active_note_for_ws, outline, false).await;
    let folder_paths = ws.folder_paths.clone();
    let create_href = format!("/new?path={}", encode_query_value(&path));
    let daily_dir = state
        .vault
        .config()
        .para
        .folder_for(ParaCategory::Daily)
        .to_string();

    let view_data = loaded.map(|(note, rendered)| {
        let encoded_path = encode_query_value(&note.path);
        let folder_part = note.path.rsplit_once('/').map(|(d, _)| d.to_string());
        let fm_entries: Vec<(String, String)> = note
            .frontmatter
            .iter()
            .filter(|(k, _)| k.as_str() != "tags" && k.as_str() != "tag" && k.as_str() != "title")
            .map(|(k, v)| {
                let s = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                (k.clone(), s)
            })
            .collect();
        let is_archived = state.vault.config().para.classify_path(&note.path)
            == Some(ParaCategory::Archive);
        let daily_nav = daily_prev_next(&note.path, &daily_dir);
        (note, rendered.html, encoded_path, folder_part, fm_entries, is_archived, daily_nav)
    });

    let v = view! {
        obsidian_shell(
            ws: ws,
            match view_data {
                Ok((note, html, encoded_path, folder_part, fm_entries, is_archived, daily_nav)) => {
                    <div class="pane-bar">
                        <div class="breadcrumb">
                            <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files" aria-label="Open file explorer">
                                (Unescaped::new_unchecked(ICON_SIDEBAR))
                            </button>
                            if let Some(ref folder) = folder_part {
                                <a class="hide-mobile" href=(format!("/browse?folder={}", encode_query_value(folder)))>(folder.as_str())</a>
                                <span class="hide-mobile">"/"</span>
                            }
                            <span class="breadcrumb-title" title=(note.path.as_str())>(note.title.as_str())</span>
                        </div>
                        <div class="pane-actions">
                            <button
                                class=(if note.starred { "icon-btn starred" } else { "icon-btn" })
                                type="button"
                                data-toggle-star="1"
                                data-note-path=(note.path.as_str())
                                data-starred=(if note.starred { "1" } else { "0" })
                                title=(if note.starred { "Remove star" } else { "Star note" })
                                aria-label=(if note.starred { "Remove star from note" } else { "Star note" })
                            >
                                if note.starred {
                                    (Unescaped::new_unchecked(ICON_STAR_FILLED))
                                } else {
                                    (Unescaped::new_unchecked(ICON_STAR))
                                }
                            </button>
                            <div class="mode-group">
                                <span class="icon-btn active" title="Reading View" aria-label="Reading View">
                                    (Unescaped::new_unchecked(ICON_EYE))
                                    <span class="hide-mobile">"Read"</span>
                                </span>
                                <a class="icon-btn" href=(format!("/edit?path={encoded_path}")) title="Edit Markdown" aria-label="Edit Markdown" data-mode-toggle="1">
                                    (Unescaped::new_unchecked(ICON_EDIT))
                                    <span class="hide-mobile">"Edit"</span>
                                </a>
                            </div>

                            <details class="menu-wrap">
                                <summary class="icon-btn" title="More note actions" aria-label="More note actions">
                                    (Unescaped::new_unchecked(ICON_MORE))
                                </summary>
                                <div class="menu-popover">
                                    <button class="menu-item" type="button" data-open-rename="1">
                                        (Unescaped::new_unchecked(ICON_RENAME))
                                        <span>"Rename / Move…"</span>
                                    </button>
                                    if !is_archived {
                                        <form method="post" action="/archive" style="margin:0">
                                            <input type="hidden" name="path" value=(note.path.as_str()) />
                                            <button class="menu-item" type="submit">
                                                (Unescaped::new_unchecked(ICON_ARCHIVE))
                                                <span>"Archive to 40-archive"</span>
                                            </button>
                                        </form>
                                    }
                                    <button class="menu-item" type="button" data-toggle-inspector="1">
                                        (Unescaped::new_unchecked(ICON_INSPECTOR))
                                        <span>"Toggle Inspector"</span>
                                    </button>
                                    <button class="menu-item" type="button" data-toggle-theme="1">
                                        (Unescaped::new_unchecked(ICON_THEME))
                                        <span>"Switch Theme"</span>
                                    </button>
                                    <div class="menu-sep"></div>
                                    <button class="menu-item danger" type="button" data-open-delete="1">
                                        (Unescaped::new_unchecked(ICON_TRASH))
                                        <span>"Move to Trash…"</span>
                                    </button>
                                </div>
                            </details>
                        </div>
                    </div>

                    <div class="canvas-scroll" data-reader-path=(note.path.as_str()) data-reader-rev=(note.revision.as_str())>
                        <article class="page-measure">
                            if let Some(ref em) = err_banner {
                                <div class="notice notice-error">(em.as_str())</div>
                            }

                            if let Some((ref prev_d, ref next_d)) = daily_nav {
                                <div class="daily-nav">
                                    <button class="icon-btn" style="border:1px solid var(--border-subtle)" type="button" data-open-daily="1" data-daily-date=(prev_d.as_str())>
                                        (Unescaped::new_unchecked(ICON_CHEVRON_LEFT))
                                        <span>(prev_d.as_str())</span>
                                    </button>
                                    <button class="icon-btn" style="border:1px solid var(--border-subtle)" type="button" data-open-daily="1" data-daily-date=(next_d.as_str())>
                                        <span>(next_d.as_str())</span>
                                        (Unescaped::new_unchecked(ICON_CHEVRON_RIGHT))
                                    </button>
                                </div>
                            }

                            // Obsidian order: Document Title FIRST, then collapsible Properties with disclosure chevron!
                            <h1 class="doc-title">(note.title.as_str())</h1>

                            <details class="properties" if !note.tags.is_empty() || !fm_entries.is_empty() { open="open" }>
                                <summary>
                                    <span class="prop-chevron">(Unescaped::new_unchecked(ICON_CHEVRON))</span>
                                    <span>"Properties"</span>
                                </summary>
                                <div class="prop-grid">
                                    if !note.tags.is_empty() {
                                        <div class="prop-row">
                                            <div class="prop-key">"tags"</div>
                                            <div class="prop-val">
                                                for t in &note.tags {
                                                    <a class="tag-pill" href=(format!("/browse?tag={}", encode_query_value(t)))>"#" (t.as_str())</a>
                                                }
                                            </div>
                                        </div>
                                    }
                                    for (k, v) in &fm_entries {
                                        <div class="prop-row">
                                            <div class="prop-key">(k.as_str())</div>
                                            <div class="prop-val">(v.as_str())</div>
                                        </div>
                                    }
                                    <details class="prop-add-details">
                                        <summary class="prop-add-trigger">"+ Add property"</summary>
                                        <form id="prop-add-form" class="prop-add-form" data-note-path=(note.path.as_str())>
                                            <div class="prop-add-field">
                                                <label for="prop-key-inp">"Property"</label>
                                                <input id="prop-key-inp" type="text" name="key" placeholder="status, aliases, tags" required="required" />
                                            </div>
                                            <div class="prop-add-field">
                                                <label for="prop-val-inp">"Value"</label>
                                                <input id="prop-val-inp" type="text" name="value" placeholder="active" />
                                            </div>
                                            <button class="icon-btn primary" style="height:32px" type="submit">"Save"</button>
                                        </form>
                                    </details>
                                </div>
                            </details>

                            <div class="prose">
                                (Unescaped::new_unchecked(html))
                            </div>
                        </article>
                    </div>

                    // Rename / Move modal with folder destination picker
                    <dialog id="rename-modal" class="modal">
                        <div class="modal-head">
                            <span>"Rename / Move Note"</span>
                            <button class="icon-btn" type="button" data-close-modal="1" aria-label="Close">"✕"</button>
                        </div>
                        <form class="modal-body" method="post" action="/rename">
                            <input type="hidden" name="old_path" value=(note.path.as_str()) />
                            <div>
                                <label class="field-label" for="rename-folder-pick">"Destination folder"</label>
                                <select id="rename-folder-pick" class="inline-input">
                                    <option value="">"/ (vault root)"</option>
                                    for fp in &folder_paths {
                                        <option value=(fp.as_str())>(fp.as_str())</option>
                                    }
                                </select>
                            </div>
                            <div>
                                <label class="field-label" for="new-path-rename">"Vault path (incoming [[wikilinks]] and relative Markdown links update automatically)"</label>
                                <input id="new-path-rename" class="inline-input mono" type="text" name="new_path" value=(note.path.as_str()) required="required" />
                            </div>
                            <div style="display:flex;justify-content:flex-end;gap:0.4rem">
                                <button class="icon-btn" type="button" data-close-modal="1">"Cancel"</button>
                                <button class="icon-btn primary" type="submit">"Move Note"</button>
                            </div>
                        </form>
                    </dialog>

                    // Explicit confirmation modal before trashing
                    <dialog id="delete-modal" class="modal">
                        <div class="modal-head">
                            <span>"Move note to Trash?"</span>
                            <button class="icon-btn" type="button" data-close-modal="1" aria-label="Close">"✕"</button>
                        </div>
                        <form class="modal-body" method="post" action="/delete">
                            <input type="hidden" name="path" value=(note.path.as_str()) />
                            <p style="margin:0;color:var(--text-muted);font-size:0.88rem">
                                "\"" (note.title.as_str()) "\" will be moved to Trash and can be restored anytime from the Trash view."
                            </p>
                            <div style="display:flex;justify-content:flex-end;gap:0.4rem">
                                <button class="icon-btn" type="button" data-close-modal="1">"Cancel"</button>
                                <button class="icon-btn danger" style="border:1px solid var(--red);padding:0 0.85rem" type="submit">"Move to Trash"</button>
                            </div>
                        </form>
                    </dialog>
                }
                Err(err) => {
                    <div class="pane-bar">
                        <div class="breadcrumb">
                            <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files">
                                (Unescaped::new_unchecked(ICON_SIDEBAR))
                            </button>
                            <span class="breadcrumb-title">"Note not found"</span>
                        </div>
                    </div>
                    <div class="canvas-scroll">
                        <div class="page-measure">
                            <div class="notice notice-error">(err.to_string())</div>
                            <div style="display:flex;gap:0.5rem">
                                <a class="icon-btn primary" style="height:36px" href=(create_href)>"Create this note"</a>
                                <a class="icon-btn" style="height:36px;border:1px solid var(--border)" href="/welcome">"Back"</a>
                            </div>
                        </div>
                    </div>
                }
            }
        )
    };
    let html = v.first().await?.render(cx);
    Ok(Response::builder()
        .status(status)
        .header(CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(html))?)
}

#[page("/edit")]
async fn edit_page(cx: &Cx) -> Result<impl View> {
    let q: PathQuery = parse_query_params(cx).unwrap_or_default();
    let path = q.path.unwrap_or_default();
    let err_msg = q.err;

    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path_clone = path.clone();

    let loaded = run_vault(move || {
        let note = vault.read_note(&path_clone)?;
        let rendered = render_preview(&vault, &note.path, &note.content);
        Ok((note, rendered))
    })
    .await;

    let (title, active_note, outline) = match &loaded {
        Ok((n, r)) => (format!("Edit {}", n.title), Some(n.clone()), r.headings.clone()),
        Err(_) => ("Edit".to_string(), None, Vec::new()),
    };

    let ws = load_workspace(cx, title, "note", active_note, outline, true).await;

    let view_data = loaded.map(|(note, rendered)| {
        let encoded_path = encode_query_value(&note.path);
        let folder_part = note.path.rsplit_once('/').map(|(d, _)| d.to_string());
        let prefix_len = note.content.len().saturating_sub(note.body.len());
        let fm_prefix = note.content[..prefix_len].to_string();
        let body_initial = note.body.clone();
        let has_fm = !fm_prefix.is_empty();
        (
            note,
            rendered.html,
            encoded_path,
            folder_part,
            fm_prefix,
            body_initial,
            has_fm,
        )
    });

    Ok(view! {
        obsidian_shell(
            ws: ws,
            match view_data {
                Ok((note, preview_html, encoded_path, folder_part, fm_prefix, body_initial, has_fm)) => {
                    <form id="editor-form" class="editor-shell" method="post" action="/edit" data-ajax-save="1">
                        <input type="hidden" name="path" value=(note.path.as_str()) />
                        <input type="hidden" name="expected_revision" value=(note.revision.as_str()) />
                        <input id="editor-frontmatter" type="hidden" name="frontmatter" value=(fm_prefix.as_str()) />
                        <input id="img-upload-input" type="file" accept="image/png,image/jpeg,image/gif,image/webp" style="display:none" />

                        <div class="pane-bar">
                            <div class="breadcrumb">
                                <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files" aria-label="Open file explorer">
                                    (Unescaped::new_unchecked(ICON_SIDEBAR))
                                </button>
                                if let Some(ref folder) = folder_part {
                                    <span class="hide-mobile">(folder.as_str())</span>
                                    <span class="hide-mobile">"/"</span>
                                }
                                <span class="breadcrumb-title" title=(note.path.as_str())>(note.title.as_str())</span>
                            </div>
                            <div class="pane-actions">
                                // Desktop mode switcher: Read | Edit | Split
                                <div class="mode-group hide-mobile">
                                    <a class="icon-btn" href=(format!("/note?path={encoded_path}")) title="Reading View" aria-label="Switch to Reading View" data-mode-toggle="1">
                                        (Unescaped::new_unchecked(ICON_EYE))
                                        <span>"Read"</span>
                                    </a>
                                    <span class="icon-btn active" title="Edit Markdown">
                                        (Unescaped::new_unchecked(ICON_EDIT))
                                        <span>"Edit"</span>
                                    </span>
                                    <button id="toggle-split" class="icon-btn" type="button" title="Toggle live split preview" aria-label="Toggle live split preview" aria-pressed="false">
                                        (Unescaped::new_unchecked(ICON_SPLIT))
                                        <span>"Split"</span>
                                    </button>
                                </div>

                                // Mobile uncluttered mode switcher: Preview (eye) | Edit (pencil) — consistent order with Reading View & Desktop!
                                <div class="mode-group mobile-only">
                                    <button id="toggle-mobile-preview" class="icon-btn" type="button" aria-label="Preview Markdown" aria-pressed="false">
                                        (Unescaped::new_unchecked(ICON_EYE))
                                    </button>
                                    <button id="toggle-mobile-edit" class="icon-btn active" type="button" aria-label="Edit Markdown" aria-pressed="true">
                                        (Unescaped::new_unchecked(ICON_EDIT))
                                    </button>
                                </div>

                                <button class="icon-btn" style="border:1px solid var(--border)" type="submit" title="Save now" aria-label="Save note">
                                    (Unescaped::new_unchecked(ICON_CHECK))
                                    <span class="hide-mobile">"Save"</span>
                                </button>

                                <details class="menu-wrap mobile-only">
                                    <summary class="icon-btn" title="More editor options" aria-label="More editor options">
                                        (Unescaped::new_unchecked(ICON_MORE))
                                    </summary>
                                    <div class="menu-popover">
                                        <a class="menu-item" href=(format!("/note?path={encoded_path}")) data-mode-toggle="1">
                                            (Unescaped::new_unchecked(ICON_EYE))
                                            <span>"Done Editing (Reading View)"</span>
                                        </a>
                                        <button class="menu-item" type="button" data-toggle-inspector="1">
                                            (Unescaped::new_unchecked(ICON_INSPECTOR))
                                            <span>"Outline & Backlinks"</span>
                                        </button>
                                        <button class="menu-item" type="button" data-toggle-theme="1">
                                            (Unescaped::new_unchecked(ICON_THEME))
                                            <span>"Switch Theme"</span>
                                        </button>
                                    </div>
                                </details>
                            </div>
                        </div>

                        <div class="editor-toolbar" role="toolbar" aria-label="Markdown formatting">
                            <button class="tb-btn" type="button" data-fmt="bold" title="Bold" aria-label="Bold">(Unescaped::new_unchecked(ICON_BOLD))</button>
                            <button class="tb-btn" type="button" data-fmt="italic" title="Italic" aria-label="Italic">(Unescaped::new_unchecked(ICON_ITALIC))</button>
                            <button class="tb-btn" type="button" data-fmt="h2" title="Toggle Heading 2" aria-label="Heading 2">(Unescaped::new_unchecked(ICON_HEADING))</button>
                            <button class="tb-btn" type="button" data-fmt="highlight" title="Highlight ==text==" aria-label="Highlight">(Unescaped::new_unchecked(ICON_HIGHLIGHT))</button>
                            <button class="tb-btn" type="button" data-fmt="code" title="Inline code" aria-label="Inline code">(Unescaped::new_unchecked(ICON_CODE))</button>
                            <span class="tb-sep"></span>
                            <button class="tb-btn" type="button" data-fmt="task" title="Toggle checklist item" aria-label="Checklist">(Unescaped::new_unchecked(ICON_CHECKLIST))</button>
                            <button class="tb-btn" type="button" data-fmt="quote" title="Blockquote" aria-label="Blockquote">(Unescaped::new_unchecked(ICON_QUOTE))</button>
                            <button class="tb-btn" type="button" data-fmt="wiki" title="Insert [[wikilink]] (or type [[)" aria-label="Insert wikilink">(Unescaped::new_unchecked(ICON_WIKILINK))</button>
                            <button class="tb-btn" type="button" data-upload-image="1" title="Attach image (or paste/drop)" aria-label="Attach image">(Unescaped::new_unchecked(ICON_IMAGE))</button>
                            if has_fm {
                                <span class="tb-sep"></span>
                                <button id="toggle-yaml" class="tb-btn" type="button" title="Show/hide raw YAML frontmatter" aria-label="Toggle raw YAML frontmatter" aria-pressed="false">
                                    (Unescaped::new_unchecked(ICON_YAML))
                                    <span class="hide-mobile">"YAML"</span>
                                </button>
                            }
                            <span id="save-status" class="save-status saved" role="status" aria-live="polite">"Saved"</span>
                        </div>

                        // Revision-safe Local Draft Recovery bar
                        <div id="draft-bar" class="draft-bar" role="alert">
                            <span>"An unsaved local draft was found for this note."</span>
                            <div style="display:flex;gap:0.35rem">
                                <button id="draft-restore" class="icon-btn primary" type="button">"Restore Draft"</button>
                                <button id="draft-discard" class="icon-btn" type="button">"Discard"</button>
                            </div>
                        </div>

                        // 409 Conflict resolution bar with LCS diff
                        <div id="conflict-bar" class="conflict-bar" role="alert">
                            <div>"This note was updated externally (e.g. by an MCP agent or another device). Choose how to resolve:"</div>
                            <div class="conflict-actions">
                                <button id="conflict-reload" class="icon-btn primary" type="button">"Reload Theirs"</button>
                                <button id="conflict-overwrite" class="icon-btn danger" style="border:1px solid var(--red)" type="button">"Overwrite With Mine"</button>
                                <button id="conflict-show-diff" class="icon-btn" style="border:1px solid var(--border)" type="button">"Show Diff"</button>
                            </div>
                            <pre id="conflict-diff" class="conflict-diff"></pre>
                        </div>

                        if let Some(ref msg) = err_msg {
                            <div style="padding:0.75rem 1.25rem 0">
                                <div class="notice notice-error" style="margin-bottom:0">(msg.as_str())</div>
                            </div>
                        }

                        <div id="editor-body" class="editor-body">
                            <div class="editor-col">
                                <div class="md-editor-wrap">
                                    <pre id="editor-highlight" class="md-editor-highlight" aria-hidden="true"></pre>
                                    <textarea
                                        id="editor-content"
                                        class="editor-textarea"
                                        name="content"
                                        aria-label="Markdown editor"
                                        spellcheck="true"
                                        autofocus="autofocus"
                                    >(format!("\n{body_initial}"))</textarea>
                                </div>
                                <div id="wiki-suggest" class="wiki-suggest" role="listbox" aria-label="Wikilink suggestions"></div>
                            </div>
                            <div
                                id="split-handle"
                                class="split-handle"
                                role="separator"
                                tabindex="0"
                                aria-orientation="vertical"
                                aria-label="Resize split preview (ArrowLeft / ArrowRight)"
                                aria-valuemin="28"
                                aria-valuemax="72"
                                aria-valuenow="50"
                                title="Drag or use arrow keys to resize split"
                            ></div>
                            <div class="preview-col">
                                <div id="live-preview" class="prose">
                                    (Unescaped::new_unchecked(preview_html))
                                </div>
                            </div>
                        </div>
                    </form>
                }
                Err(err) => {
                    <div class="pane-bar">
                        <div class="breadcrumb"><span class="breadcrumb-title">"Cannot edit"</span></div>
                    </div>
                    <div class="canvas-scroll">
                        <div class="page-measure">
                            <div class="notice notice-error">(err.to_string())</div>
                            <a class="icon-btn" href="/welcome">"Back"</a>
                        </div>
                    </div>
                }
            }
        )
    })
}

#[derive(Deserialize)]
struct EditForm {
    path: String,
    content: String,
    frontmatter: Option<String>,
    expected_revision: Option<String>,
}

#[route(POST "/edit")]
async fn edit_submit(cx: &Cx, Form(form): Form<EditForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path = form.path.clone();
    let content = form.content;
    let frontmatter = form.frontmatter.unwrap_or_default();
    let rev = form.expected_revision;

    let res = run_vault(move || {
        // Browsers submit HTML textarea forms with CRLF (`\r\n`). Match the note's existing
        // line-ending convention AND preserve YAML frontmatter when submitted without JS!
        let existing_uses_crlf = vault
            .read_note(&path)
            .map(|n| n.content.contains("\r\n"))
            .unwrap_or(false);
        let normalize_eol = |s: String| {
            if existing_uses_crlf {
                s.replace("\r\n", "\n").replace('\n', "\r\n")
            } else {
                s.replace("\r\n", "\n")
            }
        };
        let norm_body = normalize_eol(content);
        let norm_fm = normalize_eol(frontmatter);
        // Never guess frontmatter presence from `---` (a note body may start with a horizontal rule).
        // The hidden `frontmatter` field is populated iff YAML frontmatter is kept out of `<textarea>`.
        let full_doc = if !norm_fm.is_empty() {
            format!("{norm_fm}{norm_body}")
        } else {
            norm_body
        };
        let (note, changed) =
            vault.update_note_with_status(&path, &full_doc, rev.as_deref())?;
        if changed {
            let _ = vault.record_activity(
                "web",
                "update_note",
                Some(&note.path),
                &format!("Edited '{}'", note.title),
            );
        }
        Ok(note)
    })
    .await;

    match res {
        Ok(note) => redirect(&format!("/note?path={}", encode_query_value(&note.path))),
        Err(err) => redirect(&format!(
            "/edit?path={}&err={}",
            encode_query_value(&form.path),
            encode_query_value(&err.to_string())
        )),
    }
}

#[derive(Deserialize, Default)]
struct NewNoteQuery {
    category: Option<String>,
    folder: Option<String>,
    path: Option<String>,
    err: Option<String>,
}

#[component]
async fn new_note_view(
    cx: &Cx,
    default_path: String,
    initial_content: String,
    err_msg: Option<String>,
) -> Result<impl View> {
    let ws = load_workspace(cx, "New Note", "new", None, Vec::new(), false).await;
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let custom_templates: Vec<(String, String)> = run_vault(move || {
        let tpl_notes = vault.list_notes(&ListNotesFilter {
            folder: Some("templates".into()),
            limit: Some(20),
            ..Default::default()
        })?;
        let mut out = Vec::new();
        for n in tpl_notes {
            if let Ok(full) = vault.read_note(&n.path) {
                out.push((n.title, full.content));
            }
        }
        Ok(out)
    })
    .await
    .unwrap_or_default();

    let today_str = Local::now().format("%Y-%m-%d").to_string();
    let tpl_meeting = format!("---\ndate: {today_str}\ntags:\n  - meeting\n---\n\n# Meeting Notes\n\n## Attendees\n- \n\n## Agenda\n- \n\n## Action Items\n- [ ] \n");
    let tpl_project = format!("---\nstatus: active\ncreated: {today_str}\ntags:\n  - project\n---\n\n# Project Title\n\n## Goal\n\n## Milestones\n- [ ] \n\n## Notes & Links\n");
    let tpl_rfc = format!("---\nstatus: draft\ndate: {today_str}\ntags:\n  - rfc\n  - architecture\n---\n\n# RFC: Title\n\n## Context\n\n## Proposal\n\n## Trade-offs\n\n## Open Questions\n- [ ] \n");
    let tpl_person = format!("---\nrole: \ncompany: \nemail: \ncreated: {today_str}\ntags:\n  - people\n---\n\n# Full Name\n\n## Context\n\n## 1:1 Notes\n- {today_str}: \n\n## Action Items\n- [ ] \n");

    Ok(view! {
        obsidian_shell(
            ws: ws,
            <form id="editor-form" class="editor-shell" method="post" action="/new">
                <input id="img-upload-input" type="file" accept="image/png,image/jpeg,image/gif,image/webp" style="display:none" />
                <div class="pane-bar">
                    <div class="breadcrumb">
                        <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files" aria-label="Open file explorer">
                            (Unescaped::new_unchecked(ICON_SIDEBAR))
                        </button>
                        <span class="breadcrumb-title">"New Note"</span>
                    </div>
                    <div class="pane-actions">
                        <a class="icon-btn" href="/welcome">"Cancel"</a>
                        <button class="icon-btn primary" type="submit">
                            (Unescaped::new_unchecked(ICON_CHECK))
                            <span>"Create"</span>
                        </button>
                    </div>
                </div>

                <div class="editor-toolbar" role="toolbar" aria-label="Markdown formatting">
                    <button class="tb-btn" type="button" data-fmt="bold" title="Bold" aria-label="Bold">(Unescaped::new_unchecked(ICON_BOLD))</button>
                    <button class="tb-btn" type="button" data-fmt="italic" title="Italic" aria-label="Italic">(Unescaped::new_unchecked(ICON_ITALIC))</button>
                    <button class="tb-btn" type="button" data-fmt="h2" title="Heading 2" aria-label="Heading 2">(Unescaped::new_unchecked(ICON_HEADING))</button>
                    <button class="tb-btn" type="button" data-fmt="code" title="Code" aria-label="Code">(Unescaped::new_unchecked(ICON_CODE))</button>
                    <span class="tb-sep"></span>
                    <button class="tb-btn" type="button" data-fmt="task" title="Checklist" aria-label="Checklist">(Unescaped::new_unchecked(ICON_CHECKLIST))</button>
                    <button class="tb-btn" type="button" data-fmt="wiki" title="Wikilink" aria-label="Wikilink">(Unescaped::new_unchecked(ICON_WIKILINK))</button>
                    <button class="tb-btn" type="button" data-upload-image="1" title="Attach image" aria-label="Attach image">(Unescaped::new_unchecked(ICON_IMAGE))</button>
                    <span class="save-status">"Type [[ to link notes"</span>
                </div>

                <div class="canvas-scroll" style="padding-top:1.25rem">
                    <div class="page-measure">
                        if let Some(ref msg) = err_msg {
                            <div class="notice notice-error">(msg.as_str())</div>
                        }
                        <div class="chip-row" aria-label="Note templates">
                            <span style="font-size:0.74rem;color:var(--text-muted);margin-right:0.2rem">"Templates:"</span>
                            <button class="chip-btn" type="button" data-template-content=(tpl_meeting.as_str()) data-template-folder="00-inbox">"Meeting Notes"</button>
                            <button class="chip-btn" type="button" data-template-content=(tpl_project.as_str()) data-template-folder="10-projects">"Project Brief"</button>
                            <button class="chip-btn" type="button" data-template-content=(tpl_rfc.as_str()) data-template-folder="30-resources">"Technical RFC"</button>
                            <button class="chip-btn" type="button" data-template-content=(tpl_person.as_str()) data-template-folder="people">"Person"</button>
                            for (tpl_title, tpl_body) in &custom_templates {
                                <button class="chip-btn" type="button" data-template-content=(tpl_body.as_str())>(tpl_title.as_str())</button>
                            }
                        </div>
                        <label class="field-label" for="new-path">"Vault path (e.g. 10-projects/my-note.md)"</label>
                        <input
                            id="new-path"
                            class="path-input"
                            type="text"
                            name="path"
                            value=(default_path)
                            required="required"
                            autofocus="autofocus"
                        />
                    </div>
                    <div class="page-measure" style="position:relative">
                        <textarea
                            id="editor-content"
                            class="editor-textarea plain-textarea"
                            name="content"
                            aria-label="New note content"
                            placeholder="# Untitled&#10;&#10;Start writing in Markdown… Use [[wikilinks]], ==highlights==, and #tags."
                        >(initial_content)</textarea>
                        <div id="wiki-suggest" class="wiki-suggest" role="listbox"></div>
                    </div>
                </div>
            </form>
        )
    })
}

#[page("/new")]
async fn new_note_page(cx: &Cx) -> Result<impl View> {
    let q: NewNoteQuery = parse_query_params(cx).unwrap_or_default();
    let state: &WebState = app_context(cx);

    let default_path = if let Some(ref p) = q.path {
        p.clone()
    } else if let Some(ref f) = q.folder {
        let clean = f.trim().trim_matches('/');
        if clean.is_empty() {
            String::new()
        } else {
            format!("{clean}/")
        }
    } else if let Some(cat) = q.category.as_deref().and_then(parse_category_slug) {
        let folder = state.vault.config().para.folder_for(cat);
        if folder.is_empty() {
            String::new()
        } else {
            format!("{folder}/")
        }
    } else {
        format!("{}/", state.vault.config().para.folder_for(ParaCategory::Inbox))
    };

    let initial_content = if q.category.as_deref().and_then(parse_category_slug) == Some(ParaCategory::People)
        || q.folder.as_deref().map(|f| f.trim().trim_matches('/')) == Some(state.vault.config().para.folder_for(ParaCategory::People))
    {
        let today_str = Local::now().format("%Y-%m-%d").to_string();
        format!("---\nrole: \ncompany: \nemail: \ncreated: {today_str}\ntags:\n  - people\n---\n\n# Full Name\n\n## Context\n\n## 1:1 Notes\n- {today_str}: \n\n## Action Items\n- [ ] \n")
    } else {
        String::new()
    };

    Ok(view! {
        new_note_view(
            default_path: default_path,
            initial_content: initial_content,
            err_msg: q.err,
        )
    })
}

#[derive(Deserialize)]
struct NewNoteForm {
    path: String,
    content: String,
}

#[route(POST "/new")]
async fn new_note_submit(cx: &Cx, Form(form): Form<NewNoteForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path = form.path.clone();
    let content = form.content.clone();

    let res = run_vault(move || {
        let note = vault.create_note(&path, &content, None, false)?;
        let _ = vault.record_activity(
            "web",
            "create_note",
            Some(&note.path),
            &format!("Created '{}'", note.title),
        );
        Ok(note)
    })
    .await;

    match res {
        Ok(note) => redirect(&format!("/note?path={}", encode_query_value(&note.path))),
        Err(err) => {
            // Preserve the user's path and content instead of wiping on redirect!
            let err_text = err.to_string();
            let v = view! {
                new_note_view(
                    default_path: form.path,
                    initial_content: form.content,
                    err_msg: Some(err_text),
                )
            };
            let html = v.first().await?.render(cx);
            Ok(Response::builder()
                .status(StatusCode::UNPROCESSABLE_ENTITY)
                .header(CONTENT_TYPE, "text/html; charset=utf-8")
                .body(Body::from(html))?)
        }
    }
}

#[derive(Deserialize, Default)]
struct BrowseQuery {
    category: Option<String>,
    folder: Option<String>,
    tag: Option<String>,
    page: Option<usize>,
}

fn browse_page_href(q: &BrowseQuery, page: usize) -> String {
    let mut parts = Vec::new();
    if let Some(ref c) = q.category {
        parts.push(format!("category={}", encode_query_value(c)));
    }
    if let Some(ref f) = q.folder {
        parts.push(format!("folder={}", encode_query_value(f)));
    }
    if let Some(ref t) = q.tag {
        parts.push(format!("tag={}", encode_query_value(t)));
    }
    if page > 1 {
        parts.push(format!("page={page}"));
    }
    if parts.is_empty() {
        "/browse".to_string()
    } else {
        format!("/browse?{}", parts.join("&"))
    }
}

#[page("/browse")]
async fn browse_page(cx: &Cx) -> Result<impl View> {
    let q: BrowseQuery = parse_query_params(cx).unwrap_or_default();
    let category = q.category.as_deref().and_then(parse_category_slug);
    let per_page: usize = 100;
    let page = q.page.unwrap_or(1).max(1);
    let offset = (page - 1).saturating_mul(per_page);

    let heading = if let Some(cat) = category {
        category_label(cat).to_string()
    } else if let Some(ref tag) = q.tag {
        format!("#{tag}")
    } else if let Some(ref folder) = q.folder {
        folder.clone()
    } else {
        "All Notes".to_string()
    };

    let active_ribbon = match category {
        Some(ParaCategory::Inbox) => "inbox",
        Some(ParaCategory::People) => "people",
        _ => "browse",
    };

    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let filter = ListNotesFilter {
        folder: q.folder.clone(),
        category,
        tag: q.tag.clone(),
        limit: Some(per_page),
        offset: Some(offset),
        ..Default::default()
    };
    let (notes, total_matching) = run_vault(move || vault.list_notes_paged(&filter))
        .await
        .unwrap_or_default();

    let total_pages = total_matching.div_ceil(per_page).max(1);
    let last_page_href = browse_page_href(&q, total_pages);
    let prev_href = if page > 1 {
        Some(browse_page_href(&q, (page - 1).min(total_pages)))
    } else {
        None
    };
    let next_href = if offset.saturating_add(notes.len()) < total_matching {
        Some(browse_page_href(&q, page + 1))
    } else {
        None
    };
    let range_label = if notes.is_empty() {
        format!("{total_matching} notes")
    } else {
        format!(
            "Showing {}–{} of {} notes",
            offset + 1,
            offset + notes.len(),
            total_matching
        )
    };

    let new_href = if let Some(ref f) = q.folder {
        format!("/new?folder={}", encode_query_value(f))
    } else if let Some(cat) = category {
        format!("/new?category={}", category_label(cat).to_ascii_lowercase())
    } else {
        "/new".to_string()
    };

    let ws = load_workspace(cx, heading.clone(), active_ribbon, None, Vec::new(), false).await;

    Ok(view! {
        obsidian_shell(
            ws: ws,
            <div class="pane-bar">
                <div class="breadcrumb">
                    <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files">
                        (Unescaped::new_unchecked(ICON_SIDEBAR))
                    </button>
                    <span class="breadcrumb-title">(heading.as_str())</span>
                    <span>"(" (total_matching) ")"</span>
                </div>
                <div class="pane-actions">
                    <a class="icon-btn primary" href=(new_href)>
                        (Unescaped::new_unchecked(ICON_PLUS))
                        <span>"New"</span>
                    </a>
                </div>
            </div>
            <div class="canvas-scroll">
                <div class="page-measure">
                    <div style="display:flex;align-items:baseline;justify-content:space-between;gap:1rem;flex-wrap:wrap;margin-bottom:0.5rem">
                        <h1 class="doc-title" style="font-size:1.55rem;margin-bottom:0">(heading.as_str())</h1>
                        <span style="font-size:0.82rem;color:var(--text-muted)">(range_label.as_str())</span>
                    </div>
                    if notes.is_empty() {
                        if total_matching > 0 {
                            <div class="notice" style="display:flex;align-items:center;justify-content:space-between;gap:0.75rem;flex-wrap:wrap">
                                <span>"Page " (page) " is beyond the last page (" (total_pages) ")."</span>
                                <a class="icon-btn primary" href=(last_page_href.as_str())>"← Go to Page " (total_pages)</a>
                            </div>
                        } else {
                            <p style="color:var(--text-muted)">"No notes here yet."</p>
                        }
                    } else {
                        for n in &notes {
                            <div class="search-hit">
                                <a class="search-hit-title" href=(format!("/note?path={}", encode_query_value(&n.path)))>
                                    (n.title.as_str())
                                </a>
                                <div style="display:flex;flex-wrap:wrap;align-items:center;gap:0.45rem;margin-top:0.2rem">
                                    <span class="search-hit-path">(n.path.as_str())</span>
                                    <span class="search-hit-path">"· " (format_timestamp(n.modified_at))</span>
                                    for t in &n.tags {
                                        <a class="tag-pill" href=(format!("/browse?tag={}", encode_query_value(t)))>"#" (t.as_str())</a>
                                    }
                                </div>
                            </div>
                        }
                    }
                    if total_pages > 1 {
                        <nav aria-label="Browse pagination" style="display:flex;align-items:center;justify-content:space-between;gap:0.75rem;margin-top:1.2rem;padding-top:0.9rem;border-top:1px solid var(--border-subtle)">
                            if let Some(ref prev) = prev_href {
                                <a class="icon-btn" style="border:1px solid var(--border);padding:0 0.7rem" href=(prev.as_str())>"← Previous"</a>
                            } else {
                                <span style="font-size:0.8rem;color:var(--text-faint)">"← Previous"</span>
                            }
                            <span style="font-size:0.82rem;color:var(--text-muted)">"Page " (page) " of " (total_pages)</span>
                            if let Some(ref next) = next_href {
                                <a class="icon-btn" style="border:1px solid var(--border);padding:0 0.7rem" href=(next.as_str())>"Next →"</a>
                            } else {
                                <span style="font-size:0.8rem;color:var(--text-faint)">"Next →"</span>
                            }
                        </nav>
                    }
                </div>
            </div>
        )
    })
}

#[derive(Deserialize, Default)]
struct SearchQuery {
    q: Option<String>,
}

#[page("/search")]
async fn search_page(cx: &Cx) -> Result<impl View> {
    let params: SearchQuery = parse_query_params(cx).unwrap_or_default();
    let query = params.q.unwrap_or_default().trim().to_string();

    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let query_clone = query.clone();
    let hits = if query.is_empty() {
        Vec::new()
    } else {
        run_vault(move || vault.search_notes(&query_clone, None, None, 60))
            .await
            .unwrap_or_default()
    };

    let ws = load_workspace(cx, "Search", "search", None, Vec::new(), false).await;

    Ok(view! {
        obsidian_shell(
            ws: ws,
            <div class="pane-bar">
                <div class="breadcrumb">
                    <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files">
                        (Unescaped::new_unchecked(ICON_SIDEBAR))
                    </button>
                    <span class="breadcrumb-title">"Search"</span>
                </div>
            </div>
            <div class="canvas-scroll">
                <div class="page-measure">
                    <form method="get" action="/search" style="margin-bottom:0.75rem;display:flex;gap:0.5rem">
                        <input
                            id="search-query-input"
                            class="inline-input"
                            type="search"
                            name="q"
                            value=(query.as_str())
                            placeholder="Search with phrases, OR, -exclude, tag:foo, path:30-resources…"
                            aria-label="Search vault"
                            autofocus="autofocus"
                        />
                        <button class="icon-btn primary" style="height:38px;padding:0 1rem" type="submit">"Search"</button>
                    </form>
                    <div class="chip-row" aria-label="Search operators">
                        <span style="font-size:0.74rem;color:var(--text-muted)">"Operators:"</span>
                        <button class="chip-btn" type="button" data-search-op="\"exact phrase\"">"\"phrase\""</button>
                        <button class="chip-btn" type="button" data-search-op="OR">"OR"</button>
                        <button class="chip-btn" type="button" data-search-op="-exclude">"-exclude"</button>
                        <button class="chip-btn" type="button" data-search-op="tag:">"tag:"</button>
                        <button class="chip-btn" type="button" data-search-op="path:">"path:"</button>
                    </div>

                    if !query.is_empty() {
                        <div class="inspector-title" style="margin-bottom:0.65rem">
                            (hits.len()) " matches for \"" (query.as_str()) "\""
                        </div>
                        if hits.is_empty() {
                            <p style="color:var(--text-muted)">"No notes matched your query."</p>
                        } else {
                            for hit in &hits {
                                <div class="search-hit">
                                    <a class="search-hit-title" href=(format!("/note?path={}", encode_query_value(&hit.path)))>
                                        (hit.title.as_str())
                                    </a>
                                    <div style="display:flex;flex-wrap:wrap;align-items:center;gap:0.4rem;margin-top:0.18rem">
                                        <span class="search-hit-path">(hit.path.as_str())</span>
                                        for t in &hit.tags {
                                            <a class="tag-pill" href=(format!("/browse?tag={}", encode_query_value(t)))>"#" (t.as_str())</a>
                                        }
                                    </div>
                                    if !hit.snippet.is_empty() {
                                        <div class="search-hit-snippet">(hit.snippet.as_str())</div>
                                    }
                                </div>
                            }
                        }
                    }
                </div>
            </div>
        )
    })
}

#[page("/graph")]
async fn graph_page(cx: &Cx) -> Result<impl View> {
    let ws = load_workspace(cx, "Graph View", "graph", None, Vec::new(), false).await;

    Ok(view! {
        obsidian_shell(
            ws: ws,
            <div class="pane-bar">
                <div class="breadcrumb">
                    <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files" aria-label="Open file explorer">
                        (Unescaped::new_unchecked(ICON_SIDEBAR))
                    </button>
                    <span class="breadcrumb-title">"Vault Graph View"</span>
                </div>
                <div class="pane-actions">
                    <button id="graph-reset" class="icon-btn" style="border:1px solid var(--border)" type="button">"Reset View"</button>
                </div>
            </div>
            <div class="graph-stage">
                <div class="graph-controls">
                    <input id="graph-filter" class="filter-input" style="width:200px" type="search" placeholder="Highlight nodes…" aria-label="Filter graph nodes" />
                    <div class="graph-zoom-group" role="group" aria-label="Zoom controls">
                        <button id="graph-zoom-out" class="icon-btn graph-zoom-btn" type="button" title="Zoom out" aria-label="Zoom out">"−"</button>
                        <button id="graph-zoom-in" class="icon-btn graph-zoom-btn" type="button" title="Zoom in" aria-label="Zoom in">"+"</button>
                    </div>
                    <span class="graph-hint">"Drag · Pinch/Scroll · Arrows"</span>
                </div>
                <canvas
                    id="vault-graph-canvas"
                    tabindex="0"
                    role="region"
                    aria-label="Interactive vault note link graph. Use Arrow keys to cycle nodes and Enter to open."
                ></canvas>
                <details class="graph-node-panel" open="open">
                    <summary>"Graph Nodes"</summary>
                    <ul id="graph-node-list" class="graph-node-list" aria-label="Vault graph notes"></ul>
                </details>
                <div class="graph-legend">
                    <span><span class="legend-dot" style="background:#e0af68"></span>"Inbox"</span>
                    <span><span class="legend-dot" style="background:#b392ff"></span>"Projects"</span>
                    <span><span class="legend-dot" style="background:#44cf6e"></span>"Areas"</span>
                    <span><span class="legend-dot" style="background:#7dcfff"></span>"Resources"</span>
                    <span><span class="legend-dot" style="background:#898f9a"></span>"Archive"</span>
                    <span><span class="legend-dot" style="background:#ff7a90"></span>"Daily"</span>
                    <span><span class="legend-dot" style="background:#2ac3de"></span>"People"</span>
                </div>
            </div>
        )
    })
}

#[page("/activity")]
async fn activity_page(cx: &Cx) -> Result<impl View> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let items = run_vault(move || vault.list_activity(150))
        .await
        .unwrap_or_default();

    let ws = load_workspace(cx, "Activity", "activity", None, Vec::new(), false).await;

    Ok(view! {
        obsidian_shell(
            ws: ws,
            <div class="pane-bar">
                <div class="breadcrumb">
                    <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files">
                        (Unescaped::new_unchecked(ICON_SIDEBAR))
                    </button>
                    <span class="breadcrumb-title">"Agent & User Activity"</span>
                </div>
            </div>
            <div class="canvas-scroll">
                <div class="page-measure">
                    <h1 class="doc-title" style="font-size:1.55rem">"Activity Log"</h1>
                    if items.is_empty() {
                        <p style="color:var(--text-muted)">"No activity logged yet. Edits from MCP agents and the web editor appear here."</p>
                    } else {
                        for item in &items {
                            <div class="search-hit">
                                <div style="display:flex;align-items:center;gap:0.45rem;flex-wrap:wrap">
                                    <span class=(actor_class(&item.actor))>(item.actor.as_str())</span>
                                    <span class="mono" style="color:var(--text-muted);font-size:0.78rem">(item.action.as_str())</span>
                                    <span style="color:var(--text-strong)">(item.summary.as_str())</span>
                                </div>
                                <div class="search-hit-path" style="margin-top:0.2rem">
                                    (format_timestamp(item.timestamp))
                                    if let Some(ref p) = item.path {
                                        " · "
                                        <a href=(format!("/note?path={}", encode_query_value(p)))>(p.as_str())</a>
                                    }
                                </div>
                            </div>
                        }
                    }
                </div>
            </div>
        )
    })
}

#[page("/trash")]
async fn trash_page(cx: &Cx) -> Result<impl View> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let items = run_vault(move || vault.list_trash())
        .await
        .unwrap_or_default();

    let ws = load_workspace(cx, "Trash", "trash", None, Vec::new(), false).await;

    Ok(view! {
        obsidian_shell(
            ws: ws,
            <div class="pane-bar">
                <div class="breadcrumb">
                    <button class="icon-btn mobile-only" type="button" data-toggle-drawer="1" title="Files" aria-label="Open file explorer">
                        (Unescaped::new_unchecked(ICON_SIDEBAR))
                    </button>
                    <span class="breadcrumb-title">"Trash"</span>
                </div>
                if !items.is_empty() {
                    <div class="pane-actions">
                        <form method="post" action="/trash/empty" style="margin:0">
                            <button class="icon-btn danger" style="border:1px solid var(--red)" type="submit">"Empty Trash"</button>
                        </form>
                    </div>
                }
            </div>
            <div class="canvas-scroll">
                <div class="page-measure">
                    <h1 class="doc-title" style="font-size:1.55rem">"Trash"</h1>
                    if items.is_empty() {
                        <p style="color:var(--text-muted)">"Trash is empty."</p>
                    } else {
                        for item in &items {
                            <div class="search-hit" style="display:flex;align-items:center;justify-content:space-between;gap:1rem;flex-wrap:wrap">
                                <div>
                                    <div class="search-hit-title mono" style="font-size:0.9rem">(item.original_path.as_str())</div>
                                    <div class="search-hit-path">"Trashed " (item.trashed_at.as_str()) " · " (item.size_bytes) " bytes"</div>
                                </div>
                                <div style="display:flex;gap:0.4rem">
                                    <form method="post" action="/trash/restore" style="margin:0">
                                        <input type="hidden" name="trash_path" value=(item.trash_path.as_str()) />
                                        <button class="icon-btn primary" type="submit">
                                            (Unescaped::new_unchecked(ICON_ROTATE))
                                            <span>"Restore"</span>
                                        </button>
                                    </form>
                                    <form method="post" action="/trash/purge" style="margin:0">
                                        <input type="hidden" name="trash_path" value=(item.trash_path.as_str()) />
                                        <button class="icon-btn danger" style="border:1px solid var(--border)" type="submit" aria-label="Permanently delete trashed note">
                                            (Unescaped::new_unchecked(ICON_TRASH))
                                            <span>"Purge"</span>
                                        </button>
                                    </form>
                                </div>
                            </div>
                        }
                    }
                </div>
            </div>
        )
    })
}

#[derive(Deserialize)]
struct RestoreForm {
    trash_path: String,
}

#[route(POST "/trash/restore")]
async fn trash_restore_submit(cx: &Cx, Form(form): Form<RestoreForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let tp = form.trash_path;
    let res = run_vault(move || {
        let note = vault.restore_trash(&tp)?;
        let _ = vault.record_activity(
            "web",
            "restore_note",
            Some(&note.path),
            &format!("Restored '{}'", note.title),
        );
        Ok(note)
    })
    .await;

    match res {
        Ok(note) => redirect(&format!("/note?path={}", encode_query_value(&note.path))),
        Err(err) => redirect(&format!("/welcome?err={}", encode_query_value(&err.to_string()))),
    }
}

#[route(POST "/trash/purge")]
async fn trash_purge_submit(cx: &Cx, Form(form): Form<RestoreForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let tp = form.trash_path;
    let _ = run_vault(move || {
        let res = vault.purge_trash_item(&tp)?;
        let label = res
            .purged_titles
            .first()
            .cloned()
            .unwrap_or_else(|| tp.clone());
        let _ = vault.record_activity(
            "web",
            "purge_trash_item",
            None,
            &format!("Permanently deleted '{label}'"),
        );
        Ok(res)
    })
    .await;
    redirect("/trash")
}

#[route(POST "/trash/empty")]
async fn trash_empty_submit(cx: &Cx) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let _ = run_vault(move || {
        let res = vault.empty_trash()?;
        let _ = vault.record_activity(
            "web",
            "empty_trash",
            None,
            &format!("Emptied trash ({} item(s))", res.purged_count),
        );
        Ok(res)
    })
    .await;
    redirect("/trash")
}

#[derive(Deserialize)]
struct CaptureForm {
    title: String,
    content: Option<String>,
    tags: Option<String>,
}

#[route(POST "/capture")]
async fn capture_submit(cx: &Cx, Form(form): Form<CaptureForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let tags: Vec<String> = form
        .tags
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let title = form.title.clone();
    let content = form.content.unwrap_or_default();
    let content_fallback = content.clone();

    let res = run_vault(move || {
        let note = vault.capture_inbox(&title, &content, &tags, Some("web"))?;
        let _ = vault.record_activity(
            "web",
            "capture_inbox",
            Some(&note.path),
            &format!("Captured '{}' to inbox", note.title),
        );
        Ok(note)
    })
    .await;

    match res {
        Ok(note) => redirect(&format!("/note?path={}", encode_query_value(&note.path))),
        Err(err) => {
            // Preserve the user's capture text inside /new if capture fails.
            let err_text = format!("Quick capture failed: {err}");
            let fallback_path = format!(
                "00-inbox/{}.md",
                form.title.trim().replace(' ', "-").to_lowercase()
            );
            let v = view! {
                new_note_view(
                    default_path: fallback_path,
                    initial_content: content_fallback,
                    err_msg: Some(err_text),
                )
            };
            let html = v.first().await?.render(cx);
            Ok(Response::builder()
                .status(StatusCode::UNPROCESSABLE_ENTITY)
                .header(CONTENT_TYPE, "text/html; charset=utf-8")
                .body(Body::from(html))?)
        }
    }
}

#[derive(Deserialize)]
struct RenameForm {
    old_path: String,
    new_path: String,
}

#[route(POST "/rename")]
async fn rename_submit(cx: &Cx, Form(form): Form<RenameForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let old_path = form.old_path.clone();
    let new_path = form.new_path;

    let res = run_vault(move || {
        let moved = vault.move_note(&old_path, &new_path, true)?;
        let _ = vault.record_activity(
            "web",
            "move_note",
            Some(&moved.new_path),
            &format!("Moved '{}' -> '{}'", moved.old_path, moved.new_path),
        );
        Ok(moved)
    })
    .await;

    match res {
        Ok(moved) => redirect(&format!("/note?path={}", encode_query_value(&moved.new_path))),
        Err(err) => redirect(&format!(
            "/note?path={}&err={}",
            encode_query_value(&form.old_path),
            encode_query_value(&format!("Move failed: {err}"))
        )),
    }
}

#[derive(Deserialize)]
struct PathForm {
    path: String,
}

#[route(POST "/archive")]
async fn archive_submit(cx: &Cx, Form(form): Form<PathForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path = form.path.clone();

    let res = run_vault(move || {
        let moved = vault.archive_note(&path, true)?;
        let _ = vault.record_activity(
            "web",
            "archive_note",
            Some(&moved.new_path),
            &format!("Archived '{}' -> '{}'", moved.old_path, moved.new_path),
        );
        Ok(moved)
    })
    .await;

    match res {
        Ok(moved) => redirect(&format!("/note?path={}", encode_query_value(&moved.new_path))),
        Err(err) => redirect(&format!(
            "/note?path={}&err={}",
            encode_query_value(&form.path),
            encode_query_value(&format!("Archive failed: {err}"))
        )),
    }
}

#[route(POST "/delete")]
async fn delete_submit(cx: &Cx, Form(form): Form<PathForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path = form.path.clone();

    let res = run_vault(move || {
        let res = vault.delete_note(&path, false)?;
        let _ = vault.record_activity(
            "web",
            "delete_note",
            Some(&res.path),
            &format!("Moved '{}' to trash", res.title),
        );
        Ok(res)
    })
    .await;

    match res {
        Ok(deleted) => {
            if let Some(tp) = deleted.trash_path {
                redirect(&format!("/welcome?trashed={}", encode_query_value(&tp)))
            } else {
                redirect("/welcome")
            }
        }
        Err(err) => redirect(&format!(
            "/note?path={}&err={}",
            encode_query_value(&form.path),
            encode_query_value(&format!("Delete failed: {err}"))
        )),
    }
}

/// Safe non-mutating GET /daily: opens today's note if it already exists, else opens /welcome.
#[route(GET "/daily")]
async fn daily_get(cx: &Cx) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let daily_dir = state
        .vault
        .config()
        .para
        .folder_for(ParaCategory::Daily)
        .to_string();
    let today = Local::now().format("%Y-%m-%d").to_string();
    let candidate = if daily_dir.is_empty() {
        format!("{today}.md")
    } else {
        format!("{daily_dir}/{today}.md")
    };
    let vault = Arc::clone(&state.vault);
    let exists = run_vault(move || Ok(vault.read_note(&candidate).is_ok()))
        .await
        .unwrap_or(false);
    if exists {
        let rel = if daily_dir.is_empty() {
            format!("{today}.md")
        } else {
            format!("{daily_dir}/{today}.md")
        };
        redirect(&format!("/note?path={}", encode_query_value(&rel)))
    } else {
        redirect("/welcome")
    }
}

#[derive(Deserialize, Default)]
struct DailyForm {
    date: Option<String>,
}

/// POST /daily creates (if missing) and opens the daily note for the user's local date!
#[route(POST "/daily")]
async fn daily_post(cx: &Cx, Form(form): Form<DailyForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let date = form.date.filter(|d| !d.trim().is_empty());
    let res = run_vault(move || {
        let note = vault.daily_note(date.as_deref(), None, None)?;
        Ok(note)
    })
    .await;
    match res {
        Ok(note) => redirect(&format!("/note?path={}", encode_query_value(&note.path))),
        Err(err) => redirect(&format!("/welcome?err={}", encode_query_value(&err.to_string()))),
    }
}

// ---------- Cookie-authenticated JSON endpoints for interactive editor ----------

#[derive(Deserialize)]
struct SaveJsonReq {
    path: String,
    content: String,
    expected_revision: Option<String>,
}

#[route(POST "/_/save")]
async fn web_save_json(cx: &Cx, Json(body): Json<SaveJsonReq>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path_for_conflict = body.path.clone();

    let res = run_vault(move || {
        // HTML <textarea> normalizes CRLF to LF in DOM values; preserve CRLF if the note uses it.
        let existing_uses_crlf = vault
            .read_note(&body.path)
            .map(|n| n.content.contains("\r\n"))
            .unwrap_or(false);
        let content_to_save = if existing_uses_crlf {
            body.content.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            body.content
        };
        let (note, changed) = vault.update_note_with_status(
            &body.path,
            &content_to_save,
            body.expected_revision.as_deref(),
        )?;
        if changed {
            let _ = vault.record_activity(
                "web",
                "update_note",
                Some(&note.path),
                &format!("Edited '{}'", note.title),
            );
        }
        let rendered = render_preview(&vault, &note.path, &note.content);
        Ok((note, rendered.html))
    })
    .await;

    match res {
        Ok((note, html)) => {
            let payload = serde_json::json!({
                "ok": true,
                "path": note.path,
                "revision": note.revision,
                "html": html,
            });
            Ok(Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
        Err(VaultError::RevisionConflict { .. }) => {
            // Return latest server content & revision so the UI can show an inline diff & Reload/Overwrite!
            let vault2 = Arc::clone(&state.vault);
            let latest = run_vault(move || vault2.read_note(&path_for_conflict))
                .await
                .ok();
            let payload = serde_json::json!({
                "error": "Note was modified externally",
                "server_revision": latest.as_ref().map(|n| &n.revision),
                "server_content": latest.as_ref().map(|n| &n.content),
            });
            Ok(Response::builder()
                .status(StatusCode::CONFLICT)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
        Err(err) => {
            let status = match err {
                VaultError::NotFound(_) => StatusCode::NOT_FOUND,
                _ => StatusCode::BAD_REQUEST,
            };
            let payload = serde_json::json!({ "error": err.to_string() });
            Ok(Response::builder()
                .status(status)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
    }
}

#[derive(Deserialize)]
struct PreviewJsonReq {
    path: String,
    content: String,
}

#[route(POST "/_/preview")]
async fn web_preview_json(cx: &Cx, Json(body): Json<PreviewJsonReq>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let html = run_vault(move || Ok(render_preview(&vault, &body.path, &body.content).html))
        .await
        .unwrap_or_default();

    let payload = serde_json::json!({ "html": html });
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(payload.to_string()))?)
}

#[derive(Deserialize)]
struct ToggleTaskReq {
    path: String,
    line: usize,
    expected_revision: Option<String>,
}

#[route(POST "/_/toggle-task")]
async fn web_toggle_task_json(cx: &Cx, Json(body): Json<ToggleTaskReq>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let res = run_vault(move || {
        let note = vault.read_note(&body.path)?;
        if let Some(ref expected) = body.expected_revision
            && !expected.is_empty()
            && note.revision != *expected
        {
            return Err(VaultError::RevisionConflict {
                path: note.path,
                expected: expected.clone(),
                actual: note.revision,
            });
        }
        let updated = toggle_task_at_line(&note.content, body.line)
            .ok_or_else(|| VaultError::InvalidArgument("task not found at specified line".into()))?;
        let saved = vault.update_note(&note.path, &updated, Some(&note.revision))?;
        let _ = vault.record_activity(
            "web",
            "toggle_task",
            Some(&saved.path),
            &format!("Toggled task in '{}'", saved.title),
        );
        Ok(saved)
    })
    .await;

    match res {
        Ok(saved) => {
            let payload = serde_json::json!({ "ok": true, "revision": saved.revision });
            Ok(Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
        Err(err) => {
            let status = match err {
                VaultError::RevisionConflict { .. } => StatusCode::CONFLICT,
                _ => StatusCode::BAD_REQUEST,
            };
            let payload = serde_json::json!({ "error": err.to_string() });
            Ok(Response::builder()
                .status(status)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
    }
}

#[derive(Serialize)]
struct NoteIndexItem {
    path: String,
    title: String,
    aliases: Vec<String>,
}

#[route(GET "/_/notes-index")]
async fn web_notes_index_json(cx: &Cx) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let items: Vec<NoteIndexItem> = run_vault(move || {
        let entries = vault.all_notes_for_lookup()?;
        Ok(entries
            .into_iter()
            .map(|(path, title, aliases)| NoteIndexItem {
                path,
                title,
                aliases,
            })
            .collect())
    })
    .await
    .unwrap_or_default();

    let payload = serde_json::to_string(&items).unwrap_or_else(|_| "[]".into());
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(payload))?)
}

#[route(GET "/_/graph")]
async fn web_graph_json(cx: &Cx) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let graph = run_vault(move || vault.full_vault_graph()).await;
    let payload = match graph {
        Ok(g) => serde_json::to_string(&g).unwrap_or_else(|_| r#"{"nodes":[],"edges":[]}"#.into()),
        Err(_) => r#"{"nodes":[],"edges":[]}"#.into(),
    };
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(payload))?)
}

#[derive(Deserialize, Default)]
struct UploadQuery {
    name: Option<String>,
}

#[route(POST "/_/upload")]
async fn web_upload_attachment(cx: &Cx, body: Body) -> Result<Response> {
    let q: UploadQuery = parse_query_params(cx).unwrap_or_default();
    let filename = q.name.unwrap_or_else(|| "paste.png".to_string());
    let bytes = to_bytes(body, 10 * 1024 * 1024).await?;
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);

    let res = run_vault(move || vault.save_attachment(&filename, &bytes)).await;
    match res {
        Ok(path) => {
            let payload = serde_json::json!({ "ok": true, "path": path });
            Ok(Response::builder()
                .status(StatusCode::CREATED)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
        Err(err) => {
            let payload = serde_json::json!({ "error": err.to_string() });
            Ok(Response::builder()
                .status(StatusCode::BAD_REQUEST)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
    }
}

#[derive(Deserialize)]
struct FrontmatterJsonReq {
    path: String,
    key: String,
    value: String,
}

#[route(POST "/_/frontmatter")]
async fn web_update_frontmatter(cx: &Cx, Json(body): Json<FrontmatterJsonReq>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let res = run_vault(move || {
        let key = body.key.trim().to_string();
        if key.is_empty() {
            return Err(VaultError::InvalidArgument("property key cannot be empty".into()));
        }
        let mut set = Map::new();
        let mut remove = Vec::new();
        if body.value.trim().is_empty() {
            remove.push(key.clone());
        } else if key == "tags" {
            let note = vault.read_note(&body.path)?;
            let mut existing: Vec<String> = note.tags;
            for part in body.value.split(',') {
                let norm = bitop_core::parser::normalize_tag(part);
                if !norm.is_empty() && !existing.contains(&norm) {
                    existing.push(norm);
                }
            }
            set.insert(
                "tags".into(),
                Value::Array(existing.into_iter().map(Value::String).collect()),
            );
        } else if key == "aliases" {
            let vals: Vec<Value> = body
                .value
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(|s| Value::String(s.to_string()))
                .collect();
            set.insert("aliases".into(), Value::Array(vals));
        } else if key == "starred" || key == "pinned" {
            let b = body.value.trim().eq_ignore_ascii_case("true");
            set.insert(key.clone(), Value::Bool(b));
        } else {
            set.insert(key.clone(), Value::String(body.value.trim().to_string()));
        }
        let updated = vault.update_frontmatter(&body.path, &set, &remove, None)?;
        let _ = vault.record_activity(
            "web",
            "update_frontmatter",
            Some(&updated.path),
            &format!("Updated property '{key}' on '{}'", updated.title),
        );
        Ok(updated)
    })
    .await;

    match res {
        Ok(note) => {
            let payload = serde_json::json!({ "ok": true, "revision": note.revision });
            Ok(Response::builder()
                .status(StatusCode::OK)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
        Err(err) => {
            let payload = serde_json::json!({ "error": err.to_string() });
            Ok(Response::builder()
                .status(StatusCode::BAD_REQUEST)
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(payload.to_string()))?)
        }
    }
}
