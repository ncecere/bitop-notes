use std::sync::Arc;

use bitop_core::{ListNotesFilter, ParaCategory, SectionEditMode, Vault, VaultError};
use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, Implementation, ListResourceTemplatesResult,
        ListResourcesResult, PaginatedRequestParams, ReadResourceRequestParams,
        ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, ResourceTemplate,
        ServerCapabilities, ServerConfig,
    },
    service::{RequestContext, RoleServer},
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone)]
pub struct BitopMcpServer {
    vault: Arc<Vault>,
    tool_router: ToolRouter<Self>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListNotesParams {
    /// Filter by PARA category (`inbox`, `projects`, `areas`, `resources`, `archive`, `daily`).
    pub category: Option<ParaCategory>,
    /// Filter by vault-relative folder prefix (e.g. `10-projects/bitop`). Overrides `category` when set.
    pub folder: Option<String>,
    /// Filter by tag (matches exact tag or nested tags like `rust/async`).
    pub tag: Option<String>,
    /// Filter to notes containing this frontmatter key.
    pub frontmatter_key: Option<String>,
    /// Optional value to match against `frontmatter_key` (case-insensitive).
    pub frontmatter_value: Option<String>,
    /// Max number of notes to return (default 100, max 1000).
    pub limit: Option<usize>,
    /// Offset for pagination.
    pub offset: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadNoteParams {
    /// Vault-relative path to the note (e.g. `10-projects/bitop.md` or `10-projects/bitop`).
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchNotesParams {
    /// Full-text search query (matches titles, tags, and bodies).
    pub query: String,
    /// Optional PARA category filter.
    pub category: Option<ParaCategory>,
    /// Optional folder prefix filter.
    pub folder: Option<String>,
    /// Optional tag filter.
    pub tag: Option<String>,
    /// Max number of results (default 20, max 200).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct BacklinksParams {
    /// Vault-relative path of the target note.
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GraphNeighborsParams {
    /// Vault-relative path of the starting note.
    pub path: String,
    /// Hop depth (1 to 3, default 1).
    pub depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateNoteParams {
    /// Vault-relative path for the new note (e.g. `10-projects/homelab/plan.md`).
    pub path: String,
    /// Markdown content of the note.
    pub content: String,
    /// Optional YAML frontmatter key/value pairs to merge into the created note.
    pub frontmatter: Option<Map<String, Value>>,
    /// Overwrite if the note already exists (default false).
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateNoteParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Full replacement Markdown content (including frontmatter if desired).
    pub content: String,
    /// SHA-256 revision from `read_note` to prevent overwriting concurrent edits.
    pub expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EditSectionParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Heading text to target (e.g. `Tasks` or `## Tasks`, matched case-insensitively).
    pub heading: String,
    /// Markdown content to write into the section.
    pub content: String,
    /// How to apply the edit: `replace` (default), `append`, or `prepend`.
    #[serde(default)]
    pub mode: SectionEditMode,
    /// If true, create a new `## <heading>` section at the end of the note when not found.
    #[serde(default)]
    pub create_if_missing: bool,
    /// SHA-256 revision from `read_note` for optimistic concurrency control.
    pub expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AppendToNoteParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Markdown text to append to the end of the note.
    pub text: String,
    /// Create the note if it does not exist yet (default false).
    #[serde(default)]
    pub create_if_missing: bool,
    /// SHA-256 revision from `read_note` for optimistic concurrency control.
    pub expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateFrontmatterParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Frontmatter keys/values to set or update.
    #[serde(default)]
    pub set: Map<String, Value>,
    /// Frontmatter keys to remove.
    #[serde(default)]
    pub remove: Vec<String>,
    /// SHA-256 revision from `read_note` for optimistic concurrency control.
    pub expected_revision: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MoveNoteParams {
    /// Current vault-relative path.
    pub old_path: String,
    /// New vault-relative path.
    pub new_path: String,
    /// Rewrite incoming `[[wikilinks]]` in other notes to point to `new_path` (default true).
    #[serde(default = "default_true")]
    pub rewrite_links: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteNoteParams {
    /// Vault-relative path to delete.
    pub path: String,
    /// Permanently delete instead of moving to `.bitop/trash/` (default false).
    #[serde(default)]
    pub permanent: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CaptureInboxParams {
    /// Short title for the inbox note.
    pub title: String,
    /// Markdown body to capture.
    pub content: String,
    /// Additional tags (the `inbox` tag is always added automatically).
    #[serde(default)]
    pub tags: Vec<String>,
    /// Optional source label (e.g. `agent`, `meeting`, `web`).
    pub source: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ArchiveNoteParams {
    /// Vault-relative path of the note to move into the PARA Archive folder.
    pub path: String,
    /// Rewrite incoming `[[wikilinks]]` to point to the archived path (default true).
    #[serde(default = "default_true")]
    pub rewrite_links: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DailyNoteParams {
    /// Date in `YYYY-MM-DD` format (defaults to today in UTC).
    pub date: Option<String>,
    /// Optional folder override (defaults to the configured PARA daily folder).
    pub folder: Option<String>,
    /// Optional Markdown snippet to append to the daily note.
    pub append: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListActivityParams {
    /// Max number of recent activity entries to return (default 50, max 500).
    pub limit: Option<usize>,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize)]
struct VaultOverviewResponse {
    stats: bitop_core::VaultStats,
    para: bitop_core::ParaOverview,
}

#[tool_router]
impl BitopMcpServer {
    pub fn new(vault: Arc<Vault>) -> Self {
        Self {
            vault,
            tool_router: Self::tool_router(),
        }
    }

    #[tool(description = "Get vault statistics, PARA folder structure with note counts, and recent inbox items.")]
    async fn vault_overview(&self) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let resp = run_blocking(move || {
            let stats = vault.stats()?;
            let para = vault.para_overview()?;
            Ok(VaultOverviewResponse { stats, para })
        })
        .await?;
        json_tool_result(&resp)
    }

    #[tool(description = "List notes in the vault, optionally filtered by PARA category, folder, tag, or frontmatter.")]
    async fn list_notes(
        &self,
        Parameters(p): Parameters<ListNotesParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let filter = ListNotesFilter {
            folder: p.folder,
            category: p.category,
            tag: p.tag,
            frontmatter_key: p.frontmatter_key,
            frontmatter_value: p.frontmatter_value,
            limit: Some(p.limit.unwrap_or(100)),
            offset: p.offset,
        };
        let notes = run_blocking(move || vault.list_notes(&filter)).await?;
        json_tool_result(&notes)
    }

    #[tool(description = "Read a note's full Markdown content, parsed frontmatter, headings, outgoing links, backlinks, and revision hash.")]
    async fn read_note(
        &self,
        Parameters(p): Parameters<ReadNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let note = run_blocking(move || vault.read_note(&p.path)).await?;
        json_tool_result(&note)
    }

    #[tool(description = "Full-text search across note titles, tags, and bodies using SQLite FTS5 ranking and snippets.")]
    async fn search_notes(
        &self,
        Parameters(p): Parameters<SearchNotesParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let hits = run_blocking(move || {
            let folder = p.folder.or_else(|| {
                p.category
                    .map(|c| vault.config().para.folder_for(c).to_string())
            });
            vault.search_notes(
                &p.query,
                folder.as_deref(),
                p.tag.as_deref(),
                p.limit.unwrap_or(20),
            )
        })
        .await?;
        json_tool_result(&hits)
    }

    #[tool(description = "List all notes that link to a given note via [[wikilinks]] or relative Markdown links.")]
    async fn get_backlinks(
        &self,
        Parameters(p): Parameters<BacklinksParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let backlinks = run_blocking(move || vault.get_backlinks(&p.path)).await?;
        json_tool_result(&backlinks)
    }

    #[tool(description = "Traverse the note link graph (outgoing and incoming links) up to 1-3 hops from a starting note.")]
    async fn get_graph_neighbors(
        &self,
        Parameters(p): Parameters<GraphNeighborsParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let depth = p.depth.unwrap_or(1);
        let graph = run_blocking(move || vault.get_graph_neighbors(&p.path, depth)).await?;
        json_tool_result(&graph)
    }

    #[tool(description = "List all tags used in the vault along with note counts.")]
    async fn list_tags(&self) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let tags = run_blocking(move || vault.list_tags()).await?;
        json_tool_result(&tags)
    }

    #[tool(description = "Create a new Markdown note at a vault-relative path, optionally merging YAML frontmatter.")]
    async fn create_note(
        &self,
        Parameters(p): Parameters<CreateNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let note = run_blocking(move || {
            let note = vault.create_note(&p.path, &p.content, p.frontmatter.as_ref(), p.overwrite)?;
            let _ = vault.record_activity("mcp", "create_note", Some(&note.path), &format!("Created '{}'", note.title));
            Ok(note)
        })
        .await?;
        json_tool_result(&note)
    }

    #[tool(description = "Replace the full Markdown content of an existing note. Pass expected_revision from read_note to prevent conflicts.")]
    async fn update_note(
        &self,
        Parameters(p): Parameters<UpdateNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let note = run_blocking(move || {
            let note = vault.update_note(&p.path, &p.content, p.expected_revision.as_deref())?;
            let _ = vault.record_activity("mcp", "update_note", Some(&note.path), &format!("Updated '{}'", note.title));
            Ok(note)
        })
        .await?;
        json_tool_result(&note)
    }

    #[tool(description = "Edit a specific Markdown heading section (replace, append, or prepend) without rewriting the rest of the note.")]
    async fn edit_section(
        &self,
        Parameters(p): Parameters<EditSectionParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let note = run_blocking(move || {
            let heading = p.heading.clone();
            let note = vault.edit_section(
                &p.path,
                &p.heading,
                &p.content,
                p.mode,
                p.create_if_missing,
                p.expected_revision.as_deref(),
            )?;
            let _ = vault.record_activity(
                "mcp",
                "edit_section",
                Some(&note.path),
                &format!("Edited section '{heading}' in '{}'", note.title),
            );
            Ok(note)
        })
        .await?;
        json_tool_result(&note)
    }

    #[tool(description = "Append Markdown text to the end of a note.")]
    async fn append_to_note(
        &self,
        Parameters(p): Parameters<AppendToNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let note = run_blocking(move || {
            let note = vault.append_to_note(
                &p.path,
                &p.text,
                p.expected_revision.as_deref(),
                p.create_if_missing,
            )?;
            let _ = vault.record_activity("mcp", "append_to_note", Some(&note.path), &format!("Appended to '{}'", note.title));
            Ok(note)
        })
        .await?;
        json_tool_result(&note)
    }

    #[tool(description = "Update or remove YAML frontmatter fields on a note without modifying its Markdown body.")]
    async fn update_frontmatter(
        &self,
        Parameters(p): Parameters<UpdateFrontmatterParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let note = run_blocking(move || {
            let note = vault.update_frontmatter(&p.path, &p.set, &p.remove, p.expected_revision.as_deref())?;
            let _ = vault.record_activity("mcp", "update_frontmatter", Some(&note.path), &format!("Updated frontmatter on '{}'", note.title));
            Ok(note)
        })
        .await?;
        json_tool_result(&note)
    }

    #[tool(description = "Move or rename a note and optionally rewrite incoming [[wikilinks]] across the vault.")]
    async fn move_note(
        &self,
        Parameters(p): Parameters<MoveNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let res = run_blocking(move || {
            let res = vault.move_note(&p.old_path, &p.new_path, p.rewrite_links)?;
            let _ = vault.record_activity(
                "mcp",
                "move_note",
                Some(&res.new_path),
                &format!("Moved '{}' -> '{}' ({} links rewritten)", res.old_path, res.new_path, res.links_rewritten),
            );
            Ok(res)
        })
        .await?;
        json_tool_result(&res)
    }

    #[tool(description = "Delete a note (moves to .bitop/trash/ by default unless permanent=true).")]
    async fn delete_note(
        &self,
        Parameters(p): Parameters<DeleteNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let res = run_blocking(move || {
            let res = vault.delete_note(&p.path, p.permanent)?;
            let _ = vault.record_activity(
                "mcp",
                "delete_note",
                Some(&res.path),
                if res.permanent {
                    "Permanently deleted note"
                } else {
                    "Moved note to trash"
                },
            );
            Ok(res)
        })
        .await?;
        json_tool_result(&res)
    }

    #[tool(description = "Quickly capture a new note into the PARA Inbox folder with timestamp, tags, and status=inbox metadata.")]
    async fn capture_inbox(
        &self,
        Parameters(p): Parameters<CaptureInboxParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let note = run_blocking(move || {
            let note = vault.capture_inbox(&p.title, &p.content, &p.tags, p.source.as_deref())?;
            let _ = vault.record_activity("mcp", "capture_inbox", Some(&note.path), &format!("Captured '{}' to inbox", note.title));
            Ok(note)
        })
        .await?;
        json_tool_result(&note)
    }

    #[tool(description = "Archive a note into the PARA Archive folder, stamping status=archived + archived_at and rewriting incoming [[wikilinks]].")]
    async fn archive_note(
        &self,
        Parameters(p): Parameters<ArchiveNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let res = run_blocking(move || {
            let res = vault.archive_note(&p.path, p.rewrite_links)?;
            let _ = vault.record_activity(
                "mcp",
                "archive_note",
                Some(&res.new_path),
                &format!("Archived '{}' -> '{}'", res.old_path, res.new_path),
            );
            Ok(res)
        })
        .await?;
        json_tool_result(&res)
    }

    #[tool(description = "Get, create, or append to a daily note (defaults to today in the configured PARA daily folder).")]
    async fn daily_note(
        &self,
        Parameters(p): Parameters<DailyNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let note = run_blocking(move || {
            let had_append = p.append.as_deref().is_some_and(|s| !s.trim().is_empty());
            let note = vault.daily_note(p.date.as_deref(), p.folder.as_deref(), p.append.as_deref())?;
            if had_append {
                let _ = vault.record_activity("mcp", "daily_note", Some(&note.path), &format!("Updated daily note '{}'", note.title));
            }
            Ok(note)
        })
        .await?;
        json_tool_result(&note)
    }

    #[tool(description = "List recent agent and user activity events recorded in the vault.")]
    async fn list_activity(
        &self,
        Parameters(p): Parameters<ListActivityParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let limit = p.limit.unwrap_or(50);
        let items = run_blocking(move || vault.list_activity(limit)).await?;
        json_tool_result(&items)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for BitopMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        )
        .with_server_info(Implementation::new(
            "bitop-notes",
            env!("CARGO_PKG_VERSION"),
        ))
        .with_instructions(self.vault.config().agent_instructions())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let notes = run_blocking(move || {
            vault.list_notes(&ListNotesFilter {
                limit: Some(500),
                ..Default::default()
            })
        })
        .await?;

        let mut resources = Vec::with_capacity(notes.len() + 1);
        resources.push(
            Resource::new("vault:///overview", "vault-overview")
                .with_title("Vault Overview & PARA Summary")
                .with_mime_type("application/json"),
        );

        for note in notes {
            resources.push(
                Resource::new(format!("note:///{}", note.path), note.path.clone())
                    .with_title(note.title)
                    .with_mime_type("text/markdown")
                    .with_size(note.size_bytes),
            );
        }

        Ok(ListResourcesResult::with_all_items(resources))
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        let templates = vec![
            ResourceTemplate::new("note:///{path}", "vault-note")
                .with_title("Vault Markdown Note")
                .with_description("Read any Markdown note in the vault by its relative path.")
                .with_mime_type("text/markdown"),
        ];
        Ok(ListResourceTemplatesResult::with_all_items(templates))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let uri = request.uri;
        let vault = Arc::clone(&self.vault);

        if uri == "vault:///overview" {
            let overview = run_blocking(move || {
                Ok(VaultOverviewResponse {
                    stats: vault.stats()?,
                    para: vault.para_overview()?,
                })
            })
            .await?;
            let text = serde_json::to_string_pretty(&overview)
                .map_err(|e| McpError::internal_error(e.to_string(), None))?;
            let content = ResourceContents::TextResourceContents {
                uri,
                mime_type: Some("application/json".into()),
                text,
                meta: None,
            };
            return Ok(ReadResourceResponse::Complete(ReadResourceResult::new(vec![
                content,
            ])));
        }

        let Some(path) = uri.strip_prefix("note:///") else {
            return Err(McpError::invalid_params(
                format!("unsupported resource URI: {uri}"),
                None,
            ));
        };
        let path_owned = path.to_string();
        let note = run_blocking(move || vault.read_note(&path_owned)).await?;
        let content = ResourceContents::TextResourceContents {
            uri: format!("note:///{}", note.path),
            mime_type: Some("text/markdown".into()),
            text: note.content,
            meta: None,
        };
        Ok(ReadResourceResponse::Complete(ReadResourceResult::new(vec![
            content,
        ])))
    }
}

async fn run_blocking<F, T>(f: F) -> Result<T, McpError>
where
    F: FnOnce() -> Result<T, VaultError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| McpError::internal_error(format!("worker task failed: {e}"), None))?
        .map_err(map_vault_error)
}

fn json_tool_result<T: Serialize>(value: &T) -> Result<CallToolResult, McpError> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| McpError::internal_error(format!("failed to serialize result: {e}"), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn map_vault_error(err: VaultError) -> McpError {
    match err {
        VaultError::NotFound(_) => McpError::resource_not_found(err.to_string(), None),
        VaultError::InvalidPath(_, _)
        | VaultError::InvalidFrontmatter(_)
        | VaultError::InvalidArgument(_)
        | VaultError::AlreadyExists(_)
        | VaultError::SectionNotFound { .. }
        | VaultError::RevisionConflict { .. } => McpError::invalid_params(err.to_string(), None),
        other => McpError::internal_error(other.to_string(), None),
    }
}
