use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{
        Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use bitop_core::{ListNotesFilter, ParaCategory, SectionEditMode, Vault, VaultError};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::sync::broadcast::error::RecvError;

#[derive(Clone)]
pub struct ApiState {
    pub vault: Arc<Vault>,
}

#[derive(Serialize)]
struct ApiErrorBody {
    error: String,
    code: &'static str,
}

fn map_error(err: VaultError) -> Response {
    let (status, code) = match &err {
        VaultError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
        VaultError::AlreadyExists(_) => (StatusCode::CONFLICT, "already_exists"),
        VaultError::RevisionConflict { .. } => (StatusCode::CONFLICT, "revision_conflict"),
        VaultError::InvalidPath(_, _)
        | VaultError::InvalidFrontmatter(_)
        | VaultError::InvalidArgument(_)
        | VaultError::SectionNotFound { .. }
        | VaultError::AmbiguousHeading { .. }
        | VaultError::TextReplaceMismatch { .. } => (StatusCode::BAD_REQUEST, "bad_request"),
        _ => (StatusCode::INTERNAL_SERVER_ERROR, "internal_error"),
    };
    (
        status,
        Json(ApiErrorBody {
            error: err.to_string(),
            code,
        }),
    )
        .into_response()
}

async fn run_vault<F, T>(f: F) -> Result<T, Response>
where
    F: FnOnce() -> Result<T, VaultError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiErrorBody {
                    error: format!("worker panicked: {e}"),
                    code: "internal_error",
                }),
            )
                .into_response()
        })?
        .map_err(map_error)
}

#[derive(Deserialize)]
struct ListNotesQuery {
    category: Option<ParaCategory>,
    folder: Option<String>,
    tag: Option<String>,
    frontmatter_key: Option<String>,
    frontmatter_value: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
    category: Option<ParaCategory>,
    folder: Option<String>,
    tag: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct DeleteQuery {
    #[serde(default)]
    permanent: bool,
}

#[derive(Deserialize)]
struct GraphQuery {
    depth: Option<usize>,
}

#[derive(Deserialize)]
struct ActivityQuery {
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct CreateNoteBody {
    path: String,
    content: String,
    frontmatter: Option<Map<String, Value>>,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Deserialize)]
struct UpdateNoteBody {
    content: String,
    expected_revision: Option<String>,
}

#[derive(Deserialize)]
struct EditSectionBody {
    heading: String,
    content: String,
    #[serde(default)]
    mode: SectionEditMode,
    #[serde(default)]
    create_if_missing: bool,
    #[serde(default)]
    include_subsections: bool,
    occurrence: Option<usize>,
    expected_revision: Option<String>,
}

#[derive(Deserialize)]
struct MoveNoteBody {
    old_path: String,
    new_path: String,
    #[serde(default = "default_true")]
    rewrite_links: bool,
}

#[derive(Deserialize)]
struct ArchiveNoteBody {
    path: String,
    #[serde(default = "default_true")]
    rewrite_links: bool,
}

#[derive(Deserialize)]
struct CaptureInboxBody {
    title: String,
    content: String,
    #[serde(default)]
    tags: Vec<String>,
    source: Option<String>,
}

#[derive(Deserialize)]
struct DailyNoteBody {
    date: Option<String>,
    folder: Option<String>,
    append: Option<String>,
}

fn default_true() -> bool {
    true
}

pub fn router(vault: Arc<Vault>) -> Router {
    let state = ApiState { vault };
    Router::new()
        .route("/overview", get(overview))
        .route("/notes", get(list_notes).post(create_note))
        .route("/notes/move", post(move_note))
        .route("/notes/archive", post(archive_note))
        .route("/notes/section/{*path}", post(edit_section))
        .route(
            "/notes/{*path}",
            get(read_note).put(update_note).delete(delete_note),
        )
        .route("/inbox", post(capture_inbox))
        .route("/daily", post(daily_note))
        .route("/search", get(search_notes))
        .route("/tags", get(list_tags))
        .route("/folders", get(list_folders))
        .route("/graph", get(full_graph))
        .route("/graph/{*path}", get(graph_neighbors))
        .route("/activity", get(list_activity))
        .route("/events", get(events_ws))
        .with_state(state)
}

async fn overview(State(state): State<ApiState>) -> Result<Json<Value>, Response> {
    let vault = Arc::clone(&state.vault);
    let (stats, para, activity) = run_vault(move || {
        Ok((vault.stats()?, vault.para_overview()?, vault.list_activity(15)?))
    })
    .await?;
    Ok(Json(serde_json::json!({
        "stats": stats,
        "para": para,
        "recent_activity": activity,
    })))
}

async fn list_notes(
    State(state): State<ApiState>,
    Query(q): Query<ListNotesQuery>,
) -> Result<Json<Value>, Response> {
    let vault = Arc::clone(&state.vault);
    let filter = ListNotesFilter {
        folder: q.folder,
        category: q.category,
        tag: q.tag,
        frontmatter_key: q.frontmatter_key,
        frontmatter_value: q.frontmatter_value,
        limit: q.limit,
        offset: q.offset,
    };
    let notes = run_vault(move || vault.list_notes(&filter)).await?;
    Ok(Json(serde_json::json!({ "notes": notes })))
}

async fn read_note(
    State(state): State<ApiState>,
    Path(path): Path<String>,
) -> Result<Json<bitop_core::Note>, Response> {
    let vault = Arc::clone(&state.vault);
    let note = run_vault(move || vault.read_note(&path)).await?;
    Ok(Json(note))
}

async fn create_note(
    State(state): State<ApiState>,
    Json(body): Json<CreateNoteBody>,
) -> Result<(StatusCode, Json<bitop_core::Note>), Response> {
    let vault = Arc::clone(&state.vault);
    let note = run_vault(move || {
        let note = vault.create_note(
            &body.path,
            &body.content,
            body.frontmatter.as_ref(),
            body.overwrite,
        )?;
        let _ = vault.record_activity(
            "api",
            "create_note",
            Some(&note.path),
            &format!("Created '{}'", note.title),
        );
        Ok(note)
    })
    .await?;
    Ok((StatusCode::CREATED, Json(note)))
}

async fn update_note(
    State(state): State<ApiState>,
    Path(path): Path<String>,
    Json(body): Json<UpdateNoteBody>,
) -> Result<Json<bitop_core::Note>, Response> {
    let vault = Arc::clone(&state.vault);
    let note = run_vault(move || {
        let note = vault.update_note(&path, &body.content, body.expected_revision.as_deref())?;
        let _ = vault.record_activity(
            "api",
            "update_note",
            Some(&note.path),
            &format!("Updated '{}'", note.title),
        );
        Ok(note)
    })
    .await?;
    Ok(Json(note))
}

async fn edit_section(
    State(state): State<ApiState>,
    Path(path): Path<String>,
    Json(body): Json<EditSectionBody>,
) -> Result<Json<bitop_core::Note>, Response> {
    let vault = Arc::clone(&state.vault);
    let note = run_vault(move || {
        let heading = body.heading.clone();
        let opts = bitop_core::EditSectionOptions {
            mode: body.mode,
            create_if_missing: body.create_if_missing,
            include_subsections: body.include_subsections,
            occurrence: body.occurrence,
        };
        let (note, changed) = vault.edit_section_with_options_and_status(
            &path,
            &body.heading,
            &body.content,
            &opts,
            body.expected_revision.as_deref(),
        )?;
        if changed {
            let _ = vault.record_activity(
                "api",
                "edit_section",
                Some(&note.path),
                &format!("Edited section '{heading}' in '{}'", note.title),
            );
        }
        Ok(note)
    })
    .await?;
    Ok(Json(note))
}

async fn delete_note(
    State(state): State<ApiState>,
    Path(path): Path<String>,
    Query(q): Query<DeleteQuery>,
) -> Result<Json<bitop_core::DeleteNoteResult>, Response> {
    let vault = Arc::clone(&state.vault);
    let res = run_vault(move || {
        let res = vault.delete_note(&path, q.permanent)?;
        let summary = if res.permanent {
            format!("Permanently deleted '{}'", res.title)
        } else {
            format!("Moved '{}' to trash", res.title)
        };
        let _ = vault.record_activity("api", "delete_note", Some(&res.path), &summary);
        Ok(res)
    })
    .await?;
    Ok(Json(res))
}

async fn move_note(
    State(state): State<ApiState>,
    Json(body): Json<MoveNoteBody>,
) -> Result<Json<bitop_core::MoveNoteResult>, Response> {
    let vault = Arc::clone(&state.vault);
    let res = run_vault(move || {
        let res = vault.move_note(&body.old_path, &body.new_path, body.rewrite_links)?;
        let _ = vault.record_activity(
            "api",
            "move_note",
            Some(&res.new_path),
            &format!("Moved '{}' -> '{}'", res.old_path, res.new_path),
        );
        Ok(res)
    })
    .await?;
    Ok(Json(res))
}

async fn archive_note(
    State(state): State<ApiState>,
    Json(body): Json<ArchiveNoteBody>,
) -> Result<Json<bitop_core::MoveNoteResult>, Response> {
    let vault = Arc::clone(&state.vault);
    let res = run_vault(move || {
        let res = vault.archive_note(&body.path, body.rewrite_links)?;
        let _ = vault.record_activity(
            "api",
            "archive_note",
            Some(&res.new_path),
            &format!("Archived '{}' -> '{}'", res.old_path, res.new_path),
        );
        Ok(res)
    })
    .await?;
    Ok(Json(res))
}

async fn capture_inbox(
    State(state): State<ApiState>,
    Json(body): Json<CaptureInboxBody>,
) -> Result<(StatusCode, Json<bitop_core::Note>), Response> {
    let vault = Arc::clone(&state.vault);
    let note = run_vault(move || {
        let note = vault.capture_inbox(
            &body.title,
            &body.content,
            &body.tags,
            body.source.as_deref(),
        )?;
        let _ = vault.record_activity(
            "api",
            "capture_inbox",
            Some(&note.path),
            &format!("Captured '{}' to inbox", note.title),
        );
        Ok(note)
    })
    .await?;
    Ok((StatusCode::CREATED, Json(note)))
}

async fn daily_note(
    State(state): State<ApiState>,
    Json(body): Json<DailyNoteBody>,
) -> Result<Json<bitop_core::Note>, Response> {
    let vault = Arc::clone(&state.vault);
    let note = run_vault(move || {
        let had_append = body.append.as_deref().is_some_and(|s| !s.trim().is_empty());
        let note = vault.daily_note(
            body.date.as_deref(),
            body.folder.as_deref(),
            body.append.as_deref(),
        )?;
        if had_append {
            let _ = vault.record_activity(
                "api",
                "daily_note",
                Some(&note.path),
                &format!("Updated daily note '{}'", note.title),
            );
        }
        Ok(note)
    })
    .await?;
    Ok(Json(note))
}

async fn search_notes(
    State(state): State<ApiState>,
    Query(q): Query<SearchQuery>,
) -> Result<Json<Value>, Response> {
    let vault = Arc::clone(&state.vault);
    let hits = run_vault(move || {
        let folder = q.folder.or_else(|| {
            q.category
                .map(|c| vault.config().para.folder_for(c).to_string())
        });
        vault.search_notes(
            &q.q,
            folder.as_deref(),
            q.tag.as_deref(),
            q.limit.unwrap_or(20),
        )
    })
    .await?;
    Ok(Json(serde_json::json!({ "hits": hits })))
}

async fn list_tags(State(state): State<ApiState>) -> Result<Json<Value>, Response> {
    let vault = Arc::clone(&state.vault);
    let tags = run_vault(move || vault.list_tags()).await?;
    Ok(Json(serde_json::json!({ "tags": tags })))
}

async fn list_folders(State(state): State<ApiState>) -> Result<Json<Value>, Response> {
    let vault = Arc::clone(&state.vault);
    let folders = run_vault(move || vault.list_folders()).await?;
    Ok(Json(serde_json::json!({ "folders": folders })))
}

async fn full_graph(State(state): State<ApiState>) -> Result<Json<bitop_core::VaultGraph>, Response> {
    let vault = Arc::clone(&state.vault);
    let graph = run_vault(move || vault.full_vault_graph()).await?;
    Ok(Json(graph))
}

async fn graph_neighbors(
    State(state): State<ApiState>,
    Path(path): Path<String>,
    Query(q): Query<GraphQuery>,
) -> Result<Json<bitop_core::GraphNeighbors>, Response> {
    let vault = Arc::clone(&state.vault);
    let graph = run_vault(move || vault.get_graph_neighbors(&path, q.depth.unwrap_or(1))).await?;
    Ok(Json(graph))
}

async fn list_activity(
    State(state): State<ApiState>,
    Query(q): Query<ActivityQuery>,
) -> Result<Json<Value>, Response> {
    let vault = Arc::clone(&state.vault);
    let items = run_vault(move || vault.list_activity(q.limit.unwrap_or(50))).await?;
    Ok(Json(serde_json::json!({ "activity": items })))
}

async fn events_ws(
    ws: WebSocketUpgrade,
    State(state): State<ApiState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, state.vault))
}

async fn handle_ws(socket: WebSocket, vault: Arc<Vault>) {
    let mut rx = vault.subscribe();
    let (mut sender, mut receiver) = socket.split();

    // Drain incoming ping/close frames in the background so disconnects close promptly.
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            if matches!(msg, Message::Close(_)) {
                break;
            }
        }
    });

    loop {
        match rx.recv().await {
            Ok(event) => {
                if let Ok(json) = serde_json::to_string(&event)
                    && sender.send(Message::Text(json.into())).await.is_err()
                {
                    break;
                }
            }
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => break,
        }
    }

    recv_task.abort();
}
