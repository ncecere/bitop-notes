mod markdown;
mod styles;

use std::sync::Arc;

use bitop_core::{
    ActivityEntry, ListNotesFilter, Note, NoteSummary, ParaCategory, ParaOverview, Vault,
    VaultError, VaultStats,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use topcoat::{
    Result,
    context::{Cx, app_context},
    router::{
        Body, Layer, LayerFuture, Next, Path, Router, StatusCode,
        content::{Css, Form},
        header::{COOKIE, LOCATION, SET_COOKIE},
        page, parse_query_params,
        request::{headers, uri},
        response::Response,
        route,
    },
    view::{Child, Unescaped, View, component, view},
};

use crate::markdown::{encode_query_value, render_note_html};
use crate::styles::APP_CSS;

const SESSION_COOKIE: &str = "bitop_session";

#[derive(Clone)]
struct WebState {
    vault: Arc<Vault>,
    expected_session_hash: Option<String>,
}

/// Build the Topcoat web router mounted by `bitop-server`.
pub fn router(vault: Arc<Vault>, api_token: Option<String>) -> Router {
    let expected_session_hash = api_token
        .filter(|t| !t.is_empty())
        .map(|t| hash_session_token(&t));

    Router::builder()
        .app_context(WebState {
            vault,
            expected_session_hash,
        })
        .layer(AuthLayer)
        .route(app_css)
        .page(login_page)
        .route(login_submit)
        .route(logout_submit)
        .page(dashboard_page)
        .page(browse_page)
        .page(search_page)
        .page(note_page)
        .page(edit_page)
        .route(edit_submit)
        .page(new_note_page)
        .route(new_note_submit)
        .route(capture_submit)
        .route(archive_submit)
        .route(delete_submit)
        .route(daily_redirect)
        .page(activity_page)
        .build()
}

struct AuthLayer;

impl Layer for AuthLayer {
    fn path(&self) -> Option<&Path> {
        None
    }

    fn handle<'a>(&'a self, cx: &'a Cx, body: Body, next: Next<'a>) -> LayerFuture<'a> {
        Box::pin(async move {
            let state: &WebState = app_context(cx);
            let Some(ref expected_hash) = state.expected_session_hash else {
                return next.run(cx, body).await;
            };

            let req_path = uri(cx).path();
            if req_path == "/login" || req_path == "/assets/app.css" {
                return next.run(cx, body).await;
            }

            if is_authenticated(cx, expected_hash) {
                return next.run(cx, body).await;
            }

            redirect("/login")
        })
    }
}

fn is_authenticated(cx: &Cx, expected_hash: &str) -> bool {
    let hdrs = headers(cx);
    if let Some(cookie_hdr) = hdrs.get(COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie_hdr.split(';') {
            if let Some((k, v)) = part.trim().split_once('=')
                && k.trim() == SESSION_COOKIE
                && constant_time_eq(v.trim().as_bytes(), expected_hash.as_bytes())
            {
                return true;
            }
        }
    }
    if let Some(auth_hdr) = hdrs.get("authorization").and_then(|v| v.to_str().ok())
        && let Some(token) = auth_hdr.strip_prefix("Bearer ")
    {
        let hashed = hash_session_token(token);
        if constant_time_eq(hashed.as_bytes(), expected_hash.as_bytes()) {
            return true;
        }
    }
    false
}

fn hash_session_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"bitop-notes-session-v1:");
    hasher.update(token.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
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
        .map(|dt| dt.format("%Y-%m-%d %H:%M UTC").to_string())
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
    }
}

fn category_slug(cat: ParaCategory) -> &'static str {
    match cat {
        ParaCategory::Inbox => "inbox",
        ParaCategory::Projects => "projects",
        ParaCategory::Areas => "areas",
        ParaCategory::Resources => "resources",
        ParaCategory::Archive => "archive",
        ParaCategory::Daily => "daily",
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
        _ => None,
    }
}

fn actor_badge_class(actor: &str) -> &'static str {
    match actor {
        "mcp" => "badge badge-mcp",
        "web" => "badge badge-web",
        _ => "badge badge-api",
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

struct ShellData {
    title: String,
    active_nav: String,
    search_query: String,
    para: ParaOverview,
    auth_enabled: bool,
}

async fn load_shell(
    cx: &Cx,
    title: impl Into<String>,
    active_nav: impl Into<String>,
    search_query: impl Into<String>,
) -> ShellData {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let para = run_vault(move || vault.para_overview())
        .await
        .unwrap_or(ParaOverview {
            enabled: true,
            buckets: Vec::new(),
            recent_inbox: Vec::new(),
        });
    ShellData {
        title: title.into(),
        active_nav: active_nav.into(),
        search_query: search_query.into(),
        para,
        auth_enabled: state.expected_session_hash.is_some(),
    }
}

#[component]
async fn app_shell(shell: ShellData, #[default] child: Child<'_>) -> Result<impl View> {
    let page_title = format!("{} · bitop-notes", shell.title);
    let active = shell.active_nav;
    let search_q = shell.search_query;
    let buckets = shell.para.buckets;
    let auth_enabled = shell.auth_enabled;

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8" />
                <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover" />
                <title>(page_title)</title>
                <link rel="stylesheet" href="/assets/app.css" />
            </head>
            <body>
                <header class="topbar">
                    <a class="brand" href="/">
                        <span class="brand-dot"></span>
                        "bitop-notes"
                    </a>
                    <form class="search-form" method="get" action="/search">
                        <input
                            class="search-input"
                            type="search"
                            name="q"
                            value=(search_q)
                            placeholder="Search notes, tags, links…"
                            aria-label="Search notes"
                        />
                    </form>
                    <div class="topbar-actions">
                        <a class="btn btn-primary" href="/new">"+ New"</a>
                        <a class="btn hide-mobile" href="/daily">"Daily"</a>
                        <a class="btn hide-mobile" href="/activity">"Activity"</a>
                        if auth_enabled {
                            <form method="post" action="/logout" style="margin:0">
                                <button class="btn hide-mobile" type="submit">"Sign out"</button>
                            </form>
                        }
                    </div>
                </header>

                <div class="layout">
                    <aside class="sidebar">
                        <div>
                            <div class="nav-section-title">"Workspace"</div>
                            <ul class="nav-list">
                                <li>
                                    <a
                                        href="/"
                                        class=(if active == "home" { "nav-link active" } else { "nav-link" })
                                    >
                                        <span>"Dashboard"</span>
                                    </a>
                                </li>
                                <li>
                                    <a
                                        href="/daily"
                                        class=(if active == "daily" { "nav-link active" } else { "nav-link" })
                                    >
                                        <span>"Today's Note"</span>
                                    </a>
                                </li>
                                <li>
                                    <a
                                        href="/activity"
                                        class=(if active == "activity" { "nav-link active" } else { "nav-link" })
                                    >
                                        <span>"Agent Activity"</span>
                                    </a>
                                </li>
                            </ul>
                        </div>

                        <div>
                            <div class="nav-section-title">"PARA"</div>
                            <ul class="nav-list">
                                for b in &buckets {
                                    <li>
                                        <a
                                            href=(format!("/browse?category={}", category_slug(b.category)))
                                            class=(if active == category_slug(b.category) { "nav-link active" } else { "nav-link" })
                                        >
                                            <span>(category_label(b.category))</span>
                                            <span class="badge">(b.note_count)</span>
                                        </a>
                                    </li>
                                }
                            </ul>
                        </div>
                    </aside>

                    <main class="main">
                        (child)
                    </main>
                </div>

                <nav class="mobile-nav" aria-label="Primary">
                    <a href="/" class=(if active == "home" { "active" } else { "" })>"Home"</a>
                    <a href="/browse?category=inbox" class=(if active == "inbox" { "active" } else { "" })>"Inbox"</a>
                    <a href="/browse?category=projects" class=(if active == "projects" { "active" } else { "" })>"Projects"</a>
                    <a href="/daily" class=(if active == "daily" { "active" } else { "" })>"Daily"</a>
                    <a href="/activity" class=(if active == "activity" { "active" } else { "" })>"Activity"</a>
                </nav>
            </body>
        </html>
    })
}

#[route(GET "/assets/app.css")]
async fn app_css() -> Result<Css<&'static str>> {
    Ok(Css(APP_CSS))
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
                <title>"Sign in · bitop-notes"</title>
                <link rel="stylesheet" href="/assets/app.css" />
            </head>
            <body>
                <div class="login-shell">
                    <div class="card login-card">
                        <h1 class="card-title">"bitop-notes"</h1>
                        <p style="color:var(--muted);margin-top:0;font-size:0.9rem">
                            "Enter your vault access token to unlock the web workspace."
                        </p>
                        if has_error {
                            <div class="alert alert-error">"Invalid token. Please try again."</div>
                        }
                        <form class="form-grid" method="post" action="/login">
                            <div>
                                <label class="label" for="token">"Access Token"</label>
                                <input
                                    id="token"
                                    class="input"
                                    type="password"
                                    name="token"
                                    autocomplete="current-password"
                                    required="required"
                                    autofocus="autofocus"
                                />
                            </div>
                            <button class="btn btn-primary" type="submit">"Unlock Vault"</button>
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
    let Some(ref expected_hash) = state.expected_session_hash else {
        return redirect("/");
    };

    let candidate_hash = hash_session_token(form.token.trim());
    if !constant_time_eq(candidate_hash.as_bytes(), expected_hash.as_bytes()) {
        return redirect("/login?err=1");
    }

    let cookie = format!(
        "{SESSION_COOKIE}={candidate_hash}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000"
    );
    Ok(Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(SET_COOKIE, cookie)
        .header(LOCATION, "/")
        .body(Body::empty())?)
}

#[route(POST "/logout")]
async fn logout_submit() -> Result<Response> {
    let cookie = format!("{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    Ok(Response::builder()
        .status(StatusCode::SEE_OTHER)
        .header(SET_COOKIE, cookie)
        .header(LOCATION, "/login")
        .body(Body::empty())?)
}

#[page("/")]
async fn dashboard_page(cx: &Cx) -> Result<impl View> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let (stats, para, recent_notes, recent_activity) = run_vault(move || {
        Ok((
            vault.stats()?,
            vault.para_overview()?,
            vault.list_notes(&ListNotesFilter {
                limit: Some(12),
                ..Default::default()
            })?,
            vault.list_activity(10)?,
        ))
    })
    .await
    .unwrap_or_else(|_| {
        (
            VaultStats {
                vault_path: String::new(),
                note_count: 0,
                tag_count: 0,
                link_count: 0,
                unresolved_link_count: 0,
            },
            ParaOverview {
                enabled: true,
                buckets: Vec::new(),
                recent_inbox: Vec::new(),
            },
            Vec::new(),
            Vec::new(),
        )
    });

    let shell = ShellData {
        title: "Dashboard".into(),
        active_nav: "home".into(),
        search_query: String::new(),
        para: para.clone(),
        auth_enabled: state.expected_session_hash.is_some(),
    };

    Ok(view! {
        app_shell(
            shell: shell,
            <section class="para-grid">
                for b in &para.buckets {
                    <a class="para-tile" href=(format!("/browse?category={}", category_slug(b.category)))>
                        <span class="para-tile-count">(b.note_count)</span>
                        <span class="para-tile-label">(category_label(b.category))</span>
                        <span class="para-tile-folder">(b.folder.as_str())</span>
                    </a>
                }
            </section>

            <section class="card">
                <h2 class="card-title">
                    <span>"Quick Capture to Inbox"</span>
                    <span class="badge">(format!("{} notes · {} tags · {} links", stats.note_count, stats.tag_count, stats.link_count))</span>
                </h2>
                <form class="form-grid" method="post" action="/capture">
                    <div class="form-row">
                        <div>
                            <label class="label" for="cap-title">"Title"</label>
                            <input id="cap-title" class="input" type="text" name="title" placeholder="Idea, meeting note, link…" required="required" />
                        </div>
                        <div>
                            <label class="label" for="cap-tags">"Tags (comma-separated)"</label>
                            <input id="cap-tags" class="input" type="text" name="tags" placeholder="k8s, rust, todo" />
                        </div>
                    </div>
                    <div>
                        <label class="label" for="cap-content">"Markdown"</label>
                        <textarea id="cap-content" class="textarea" name="content" placeholder="Write markdown or [[wikilinks]]…"></textarea>
                    </div>
                    <div style="display:flex;justify-content:flex-end">
                        <button class="btn btn-primary" type="submit">"Capture to Inbox"</button>
                    </div>
                </form>
            </section>

            <section class="card">
                <h2 class="card-title">
                    <span>"Recent Notes"</span>
                    <a class="btn" href="/browse">"All notes"</a>
                </h2>
                note_list(notes: recent_notes, empty_message: "No notes yet. Capture one above or connect an MCP agent!")
            </section>

            <section class="card">
                <h2 class="card-title">
                    <span>"Recent Agent & User Activity"</span>
                    <a class="btn" href="/activity">"View all"</a>
                </h2>
                activity_list(items: recent_activity)
            </section>
        )
    })
}

#[derive(Deserialize, Default)]
struct BrowseQuery {
    category: Option<String>,
    folder: Option<String>,
    tag: Option<String>,
}

#[page("/browse")]
async fn browse_page(cx: &Cx) -> Result<impl View> {
    let q: BrowseQuery = parse_query_params(cx).unwrap_or_default();
    let category = q.category.as_deref().and_then(parse_category_slug);

    let heading = if let Some(cat) = category {
        category_label(cat).to_string()
    } else if let Some(ref tag) = q.tag {
        format!("#{tag}")
    } else if let Some(ref folder) = q.folder {
        folder.clone()
    } else {
        "All Notes".to_string()
    };

    let active_nav = category
        .map(|c| category_slug(c).to_string())
        .unwrap_or_else(|| "browse".to_string());

    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let filter = ListNotesFilter {
        folder: q.folder.clone(),
        category,
        tag: q.tag.clone(),
        limit: Some(200),
        ..Default::default()
    };
    let (notes, tags) = run_vault(move || Ok((vault.list_notes(&filter)?, vault.list_tags()?)))
        .await
        .unwrap_or_default();

    let new_href = match category {
        Some(cat) => format!("/new?category={}", category_slug(cat)),
        None => "/new".to_string(),
    };

    let shell = load_shell(cx, heading.clone(), active_nav, "").await;
    let note_count = notes.len();

    Ok(view! {
        app_shell(
            shell: shell,
            <section class="card">
                <h1 class="card-title">
                    <span>(heading) " (" (note_count) ")"</span>
                    <a class="btn btn-primary" href=(new_href)>"+ New Note"</a>
                </h1>
                note_list(notes: notes, empty_message: "No notes match this filter yet.")
            </section>

            if !tags.is_empty() {
                <section class="card">
                    <h2 class="card-title">"Tags"</h2>
                    <div style="display:flex;flex-wrap:wrap;gap:0.45rem">
                        for t in &tags {
                            <a class="tag-chip" href=(format!("/browse?tag={}", encode_query_value(&t.tag)))>
                                "#" (t.tag.as_str()) " (" (t.count) ")"
                            </a>
                        }
                    </div>
                </section>
            }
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
        run_vault(move || vault.search_notes(&query_clone, None, None, 50))
            .await
            .unwrap_or_default()
    };

    let shell = load_shell(cx, "Search", "search", query.clone()).await;

    Ok(view! {
        app_shell(
            shell: shell,
            <section class="card">
                <h1 class="card-title">
                    if query.is_empty() {
                        <span>"Search Vault"</span>
                    } else {
                        <span>"Results for \"" (query.as_str()) "\" (" (hits.len()) ")"</span>
                    }
                </h1>
                if hits.is_empty() {
                    <p style="color:var(--muted);margin:0">
                        if query.is_empty() {
                            "Type keywords in the search bar above to run SQLite FTS5 search."
                        } else {
                            "No matching notes found."
                        }
                    </p>
                } else {
                    <ul class="note-list">
                        for hit in &hits {
                            <li class="note-item">
                                <a class="note-item-title" href=(format!("/note?path={}", encode_query_value(&hit.path)))>
                                    (hit.title.as_str())
                                </a>
                                <div class="note-item-meta">
                                    <span class="mono">(hit.path.as_str())</span>
                                    for t in &hit.tags {
                                        <a class="tag-chip" href=(format!("/browse?tag={}", encode_query_value(t)))>"#" (t.as_str())</a>
                                    }
                                </div>
                                if !hit.snippet.is_empty() {
                                    <div style="font-size:0.88rem;color:var(--muted)">(hit.snippet.as_str())</div>
                                }
                            </li>
                        }
                    </ul>
                }
            </section>
        )
    })
}

#[derive(Deserialize, Default)]
struct PathQuery {
    path: Option<String>,
    err: Option<String>,
}

#[page("/note")]
async fn note_page(cx: &Cx) -> Result<impl View> {
    let q: PathQuery = parse_query_params(cx).unwrap_or_default();
    let path = q.path.unwrap_or_default();
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path_clone = path.clone();

    let loaded: std::result::Result<Note, VaultError> =
        run_vault(move || vault.read_note(&path_clone)).await;

    let (title, active_nav) = match &loaded {
        Ok(note) => {
            let nav = state
                .vault
                .config()
                .para
                .classify_path(&note.path)
                .map(|c| category_slug(c).to_string())
                .unwrap_or_default();
            (note.title.clone(), nav)
        }
        Err(_) => ("Note Not Found".to_string(), String::new()),
    };
    let shell = load_shell(cx, title, active_nav, "").await;

    let note_view_data = loaded.map(|note| {
        let rendered_html = render_note_html(&note);
        let encoded_path = encode_query_value(&note.path);
        let fm_entries: Vec<(String, String)> = note
            .frontmatter
            .iter()
            .map(|(k, v)| {
                let s = match v {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                (k.clone(), s)
            })
            .collect();
        let is_archived = state
            .vault
            .config()
            .para
            .classify_path(&note.path)
            == Some(ParaCategory::Archive);
        (note, rendered_html, encoded_path, fm_entries, is_archived)
    });
    let create_href = format!("/new?path={}", encode_query_value(&path));

    Ok(view! {
        app_shell(
            shell: shell,
            match note_view_data {
                Ok((note, rendered_html, encoded_path, fm_entries, is_archived)) => {
                    <article class="card">
                        <div class="note-header">
                            <div>
                                <h1 class="note-title">(note.title.as_str())</h1>
                                <div class="note-item-meta">
                                    <span class="mono">(note.path.as_str())</span>
                                    <span>"·"</span>
                                    <span>(format_timestamp(note.modified_at))</span>
                                </div>
                            </div>
                            <div class="note-actions">
                                <a class="btn btn-primary" href=(format!("/edit?path={encoded_path}"))>"Edit"</a>
                                if !is_archived {
                                    <form method="post" action="/archive" style="margin:0">
                                        <input type="hidden" name="path" value=(note.path.as_str()) />
                                        <button class="btn" type="submit">"Archive"</button>
                                    </form>
                                }
                                <form method="post" action="/delete" style="margin:0">
                                    <input type="hidden" name="path" value=(note.path.as_str()) />
                                    <button class="btn btn-danger" type="submit">"Trash"</button>
                                </form>
                            </div>
                        </div>

                        if !note.tags.is_empty() || !fm_entries.is_empty() {
                            <div style="display:flex;flex-wrap:wrap;gap:0.4rem;margin-bottom:1rem">
                                for t in &note.tags {
                                    <a class="tag-chip" href=(format!("/browse?tag={}", encode_query_value(t)))>"#" (t.as_str())</a>
                                }
                                for (k, v) in &fm_entries {
                                    if k != "tags" && k != "tag" && k != "title" {
                                        <span class="badge">(k.as_str()) ": " (v.as_str())</span>
                                    }
                                }
                            </div>
                        }

                        <div class="prose">
                            (Unescaped::new_unchecked(rendered_html))
                        </div>
                    </article>

                    if !note.backlinks.is_empty() || !note.outgoing_links.is_empty() {
                        <section class="card">
                            <h2 class="card-title">"Connections"</h2>
                            if !note.backlinks.is_empty() {
                                <div style="margin-bottom:0.85rem">
                                    <div class="label">"Backlinks (" (note.backlinks.len()) ")"</div>
                                    <ul class="note-list">
                                        for bl in &note.backlinks {
                                            <li class="note-item">
                                                <a class="note-item-title" href=(format!("/note?path={}", encode_query_value(&bl.source_path)))>
                                                    (bl.source_title.as_str())
                                                </a>
                                                <span class="mono" style="color:var(--muted)">(bl.source_path.as_str())</span>
                                            </li>
                                        }
                                    </ul>
                                </div>
                            }
                            if !note.outgoing_links.is_empty() {
                                <div>
                                    <div class="label">"Outgoing Links (" (note.outgoing_links.len()) ")"</div>
                                    <div style="display:flex;flex-wrap:wrap;gap:0.45rem">
                                        for link in &note.outgoing_links {
                                            if let Some(ref target) = link.target_path {
                                                <a class="btn" href=(format!("/note?path={}", encode_query_value(target)))>
                                                    (link.alias.as_deref().unwrap_or(&link.target_raw))
                                                </a>
                                            } else {
                                                <a class="btn" style="color:var(--muted)" href=(format!("/new?path={}", encode_query_value(&link.target_raw)))>
                                                    (link.alias.as_deref().unwrap_or(&link.target_raw)) " (create)"
                                                </a>
                                            }
                                        }
                                    </div>
                                </div>
                            }
                        </section>
                    }
                }
                Err(err) => {
                    <section class="card">
                        <div class="alert alert-error">(err.to_string())</div>
                        <div style="display:flex;gap:0.5rem">
                            <a class="btn btn-primary" href=(create_href)>"Create this note"</a>
                            <a class="btn" href="/">"Back to dashboard"</a>
                        </div>
                    </section>
                }
            }
        )
    })
}

#[page("/edit")]
async fn edit_page(cx: &Cx) -> Result<impl View> {
    let q: PathQuery = parse_query_params(cx).unwrap_or_default();
    let path = q.path.unwrap_or_default();
    let conflict_msg = q.err;

    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path_clone = path.clone();

    let loaded = run_vault(move || vault.read_note(&path_clone)).await;
    let shell = load_shell(cx, format!("Edit {path}"), "", "").await;

    Ok(view! {
        app_shell(
            shell: shell,
            match loaded {
                Ok(note) => {
                    <section class="card">
                        <h1 class="card-title">
                            <span>"Editing " (note.title.as_str())</span>
                            <span class="mono" style="color:var(--muted);font-weight:400">(note.path.as_str())</span>
                        </h1>
                        if let Some(ref msg) = conflict_msg {
                            <div class="alert alert-error">(msg.as_str())</div>
                        }
                        <form class="form-grid" method="post" action="/edit">
                            <input type="hidden" name="path" value=(note.path.as_str()) />
                            <input type="hidden" name="expected_revision" value=(note.revision.as_str()) />
                            <div>
                                <label class="label" for="editor-content">"Markdown (including YAML frontmatter)"</label>
                                <textarea id="editor-content" class="textarea textarea-editor" name="content">(note.content.as_str())</textarea>
                            </div>
                            <div style="display:flex;gap:0.5rem;justify-content:flex-end">
                                <a class="btn" href=(format!("/note?path={}", encode_query_value(&note.path)))>"Cancel"</a>
                                <button class="btn btn-primary" type="submit">"Save Changes"</button>
                            </div>
                        </form>
                    </section>
                }
                Err(err) => {
                    <section class="card">
                        <div class="alert alert-error">(err.to_string())</div>
                        <a class="btn" href="/">"Back to dashboard"</a>
                    </section>
                }
            }
        )
    })
}

#[derive(Deserialize)]
struct EditForm {
    path: String,
    content: String,
    expected_revision: Option<String>,
}

#[route(POST "/edit")]
async fn edit_submit(cx: &Cx, Form(form): Form<EditForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path = form.path.clone();
    let content = form.content;
    let rev = form.expected_revision;

    let res = run_vault(move || {
        let note = vault.update_note(&path, &content, rev.as_deref())?;
        let _ = vault.record_activity(
            "web",
            "update_note",
            Some(&note.path),
            &format!("Edited '{}'", note.title),
        );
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
    path: Option<String>,
    err: Option<String>,
}

#[page("/new")]
async fn new_note_page(cx: &Cx) -> Result<impl View> {
    let q: NewNoteQuery = parse_query_params(cx).unwrap_or_default();
    let state: &WebState = app_context(cx);

    let default_path = if let Some(ref p) = q.path {
        p.clone()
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

    let err_msg = q.err;
    let shell = load_shell(cx, "New Note", "", "").await;

    Ok(view! {
        app_shell(
            shell: shell,
            <section class="card">
                <h1 class="card-title">"Create Note"</h1>
                if let Some(ref msg) = err_msg {
                    <div class="alert alert-error">(msg.as_str())</div>
                }
                <form class="form-grid" method="post" action="/new">
                    <div>
                        <label class="label" for="new-path">"Vault Path (e.g. 10-projects/my-project.md)"</label>
                        <input id="new-path" class="input mono" type="text" name="path" value=(default_path) required="required" />
                    </div>
                    <div>
                        <label class="label" for="new-content">"Markdown Content"</label>
                        <textarea id="new-content" class="textarea textarea-editor" name="content" placeholder="# Title&#10;&#10;Start writing…"></textarea>
                    </div>
                    <div style="display:flex;gap:0.5rem;justify-content:flex-end">
                        <a class="btn" href="/">"Cancel"</a>
                        <button class="btn btn-primary" type="submit">"Create Note"</button>
                    </div>
                </form>
            </section>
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
    let content = form.content;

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
        Err(err) => redirect(&format!(
            "/new?path={}&err={}",
            encode_query_value(&form.path),
            encode_query_value(&err.to_string())
        )),
    }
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
    let title = form.title;
    let content = form.content.unwrap_or_default();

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
        Err(_) => redirect("/"),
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
        Err(_) => redirect(&format!("/note?path={}", encode_query_value(&form.path))),
    }
}

#[route(POST "/delete")]
async fn delete_submit(cx: &Cx, Form(form): Form<PathForm>) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let path = form.path;

    let _ = run_vault(move || {
        let res = vault.delete_note(&path, false)?;
        let _ = vault.record_activity("web", "delete_note", Some(&res.path), "Moved note to trash");
        Ok(res)
    })
    .await;

    redirect("/")
}

#[route(GET "/daily")]
async fn daily_redirect(cx: &Cx) -> Result<Response> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let res = run_vault(move || vault.daily_note(None, None, None)).await;
    match res {
        Ok(note) => redirect(&format!("/note?path={}", encode_query_value(&note.path))),
        Err(_) => redirect("/"),
    }
}

#[page("/activity")]
async fn activity_page(cx: &Cx) -> Result<impl View> {
    let state: &WebState = app_context(cx);
    let vault = Arc::clone(&state.vault);
    let items = run_vault(move || vault.list_activity(100))
        .await
        .unwrap_or_default();

    let shell = load_shell(cx, "Agent Activity", "activity", "").await;
    let event_count = items.len();

    Ok(view! {
        app_shell(
            shell: shell,
            <section class="card">
                <h1 class="card-title">
                    <span>"Agent & User Activity Log"</span>
                    <span class="badge">(event_count) " events"</span>
                </h1>
                activity_list(items: items)
            </section>
        )
    })
}

#[component]
async fn note_list(notes: Vec<NoteSummary>, empty_message: &str) -> Result<impl View> {
    let empty_owned = empty_message.to_string();
    Ok(view! {
        if notes.is_empty() {
            <p style="color:var(--muted);margin:0">(empty_owned)</p>
        } else {
            <ul class="note-list">
                for n in &notes {
                    <li class="note-item">
                        <a class="note-item-title" href=(format!("/note?path={}", encode_query_value(&n.path)))>
                            (n.title.as_str())
                        </a>
                        <div class="note-item-meta">
                            <span class="mono">(n.path.as_str())</span>
                            <span>"·"</span>
                            <span>(format_timestamp(n.modified_at))</span>
                            for t in &n.tags {
                                <a class="tag-chip" href=(format!("/browse?tag={}", encode_query_value(t)))>"#" (t.as_str())</a>
                            }
                        </div>
                    </li>
                }
            </ul>
        }
    })
}

#[component]
async fn activity_list(items: Vec<ActivityEntry>) -> Result<impl View> {
    Ok(view! {
        if items.is_empty() {
            <p style="color:var(--muted);margin:0">"No activity recorded yet. Edits from MCP agents, the web UI, or API will appear here."</p>
        } else {
            <ul class="note-list">
                for item in &items {
                    <li class="note-item">
                        <div style="display:flex;align-items:center;gap:0.45rem;flex-wrap:wrap">
                            <span class=(actor_badge_class(&item.actor))>(item.actor.as_str())</span>
                            <span class="mono" style="color:var(--muted)">(item.action.as_str())</span>
                            <span>(item.summary.as_str())</span>
                        </div>
                        <div class="note-item-meta">
                            <span>(format_timestamp(item.timestamp))</span>
                            if let Some(ref p) = item.path {
                                <span>"·"</span>
                                <a class="mono" href=(format!("/note?path={}", encode_query_value(p)))>(p.as_str())</a>
                            }
                        </div>
                    </li>
                }
            </ul>
        }
    })
}
