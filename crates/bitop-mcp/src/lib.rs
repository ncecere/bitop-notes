use std::sync::Arc;

use bitop_core::{
    ActivityEntry, ActivityFilter, Backlink, DeleteNoteResult, EditSectionOptions, FolderSummary,
    GraphNeighbors, Heading, ListNotesFilter, Note, NoteLink, NoteSummary, ParaCategory,
    ParaOverview, PurgeTrashResult, SearchHit, SectionEditMode, TagCount, TrashItem, Vault,
    VaultError, VaultStats, parser,
};
use chrono::DateTime;
use percent_encoding::{AsciiSet, CONTROLS, percent_decode_str, utf8_percent_encode};
use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::{
        router::{prompt::PromptRouter, tool::ToolRouter},
        tool::schema_for_output,
        wrapper::Parameters,
    },
    model::{
        CallToolResult, ContentBlock, GetPromptResult, Implementation, ListResourceTemplatesResult,
        ListResourcesResult, PaginatedRequestParams, PromptMessage, ReadResourceRequestParams,
        ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, ResourceTemplate,
        Role, ServerCapabilities, ServerConfig,
    },
    prompt, prompt_handler, prompt_router,
    service::{RequestContext, RoleServer},
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Percent-encoding set for individual URI path segments inside `note:///{+path}`.
const PATH_SEGMENT_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}')
    .add(b'[').add(b']');

#[derive(Clone)]
pub struct BitopMcpServer {
    vault: Arc<Vault>,
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

// ---------- Tool Input Parameters ----------

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListNotesParams {
    /// Filter by PARA category (`inbox`, `projects`, `areas`, `resources`, `archive`, `daily`, `people`).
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
    /// Optional heading or hierarchical heading path (`Parent > Child`) to read just that section.
    pub section: Option<String>,
    /// Optional 1-based occurrence index to disambiguate duplicate headings when `section` is specified.
    #[schemars(range(min = 1))]
    pub occurrence: Option<usize>,
    /// Include child subsections when `section` is specified (default true).
    #[serde(default = "default_true")]
    pub include_subsections: bool,
    /// Include full Markdown body/content (default true; set false for fast metadata/revision/headings lookup).
    #[serde(default = "default_true")]
    pub include_body: bool,
    /// Optional maximum byte length for returned `body`/`content` (truncates cleanly at UTF-8 boundary).
    pub max_bytes: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchNotesParams {
    /// Full-text search query. Supports `"exact phrase"`, `OR`, `-exclude`, `tag:foo`, and `path:folder`.
    pub query: String,
    /// Optional PARA category filter (applied before BM25 ranking and limit).
    pub category: Option<ParaCategory>,
    /// Optional folder prefix filter (applied before BM25 ranking and limit).
    pub folder: Option<String>,
    /// Optional tag filter (applied before BM25 ranking and limit).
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
    /// Overwrite if the note already exists (default false). When true on an existing note, pass `expected_revision` or `force: true`.
    #[serde(default)]
    pub overwrite: bool,
    /// SHA-256 revision from `read_note` required when overwriting an existing note unless `force: true`.
    pub expected_revision: Option<String>,
    /// Explicitly allow overwriting an existing note without `expected_revision` (default false).
    #[serde(default)]
    pub force: bool,
    /// Allow creating a note directly in the vault root instead of a PARA folder (default false).
    #[serde(default)]
    pub allow_root: bool,
    /// Include the full `Note` payload in the response instead of the compact summary (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateNoteParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Full replacement Markdown content (including frontmatter if desired).
    pub content: String,
    /// SHA-256 revision from `read_note` to prevent overwriting concurrent edits (required unless `force: true`).
    pub expected_revision: Option<String>,
    /// Explicitly bypass optimistic revision checking (default false).
    #[serde(default)]
    pub force: bool,
    /// Include the full `Note` payload in the response instead of the compact summary (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReplaceTextParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Exact literal text to search for inside the note.
    pub old_text: String,
    /// Replacement text.
    pub new_text: String,
    /// Expected number of occurrences to replace (default 1; pass 0 to replace all matches).
    pub expected_count: Option<usize>,
    /// SHA-256 revision from `read_note` for optimistic concurrency control (required unless `force: true`).
    pub expected_revision: Option<String>,
    /// Explicitly bypass optimistic revision checking (default false).
    #[serde(default)]
    pub force: bool,
    /// Include the full `Note` payload in the response instead of the compact summary (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EditSectionParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Heading text (`Tasks`, `## Tasks`) or hierarchical path (`Work > Tasks`) matched case-insensitively.
    pub heading: String,
    /// Markdown content to write into the section.
    pub content: String,
    /// How to apply the edit: `replace` (default), `append`, or `prepend`.
    #[serde(default)]
    pub mode: SectionEditMode,
    /// When `mode=replace`, set true to also replace nested child subsections (`###` under `##`); defaults to false (preserves child subsections).
    #[serde(default)]
    pub include_subsections: bool,
    /// Optional 1-based occurrence index to disambiguate duplicate headings.
    #[schemars(range(min = 1))]
    pub occurrence: Option<usize>,
    /// If true, create a new `## <heading>` section at the end of the note when not found.
    #[serde(default)]
    pub create_if_missing: bool,
    /// SHA-256 revision from `read_note` for optimistic concurrency control.
    pub expected_revision: Option<String>,
    /// Include the full `Note` payload in the response instead of the compact summary (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenameHeadingParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Existing heading text or hierarchical path (`Parent > Child`).
    pub heading: String,
    /// New heading text (without `#` prefix).
    pub new_heading: String,
    /// Optional 1-based occurrence index to disambiguate duplicate headings.
    #[schemars(range(min = 1))]
    pub occurrence: Option<usize>,
    /// Rewrite `[[wikilink#Old Heading]]` and relative Markdown `[label](note.md#Old%20Heading)` links across the vault (default true).
    #[serde(default = "default_true")]
    pub update_links: bool,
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
    /// Include the full `Note` payload in the response instead of the compact summary (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateFrontmatterParams {
    /// Vault-relative path to the note.
    pub path: String,
    /// Frontmatter keys/values to set or update (preserves existing key order).
    #[serde(default)]
    pub set: Map<String, Value>,
    /// Frontmatter keys to remove.
    #[serde(default)]
    pub remove: Vec<String>,
    /// SHA-256 revision from `read_note` for optimistic concurrency control.
    pub expected_revision: Option<String>,
    /// Include the full `Note` payload in the response instead of the compact summary (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MoveNoteParams {
    /// Current vault-relative path.
    pub old_path: String,
    /// New vault-relative path.
    pub new_path: String,
    /// Rewrite incoming `[[wikilinks]]` plus incoming and outgoing relative Markdown links (default true).
    #[serde(default = "default_true")]
    pub rewrite_links: bool,
    /// Optional SHA-256 revision from `read_note` to ensure the note hasn't changed before moving.
    pub expected_revision: Option<String>,
    /// Include the full `Note` payload in the response (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteNoteParams {
    /// Vault-relative path to delete.
    pub path: String,
    /// Permanently delete instead of moving to `.bitop/trash/` (default false). When true, pass `expected_revision` or `force: true`.
    #[serde(default)]
    pub permanent: bool,
    /// SHA-256 revision from `read_note` to guard against deleting a modified note.
    pub expected_revision: Option<String>,
    /// Explicitly allow permanent deletion without `expected_revision` (default false).
    #[serde(default)]
    pub force: bool,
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
    /// Include the full `Note` payload in the response (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ArchiveNoteParams {
    /// Vault-relative path of the note to move into the PARA Archive folder.
    pub path: String,
    /// Rewrite incoming `[[wikilinks]]` plus incoming and outgoing relative Markdown links to point to the archived path (default true).
    #[serde(default = "default_true")]
    pub rewrite_links: bool,
    /// Optional SHA-256 revision from `read_note` for optimistic concurrency control.
    pub expected_revision: Option<String>,
    /// Include the full `Note` payload in the response (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DailyNoteParams {
    /// Date in `YYYY-MM-DD` format (defaults to today in the server's local timezone).
    pub date: Option<String>,
    /// Optional folder override (defaults to the configured PARA daily folder).
    pub folder: Option<String>,
    /// Optional Markdown snippet to append to the daily note.
    pub append: Option<String>,
    /// Include the full `Note` payload in the response (default true for reading a daily note).
    #[serde(default = "default_true")]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SinceTimestamp {
    /// Unix timestamp in seconds (e.g. `1796700000`).
    Unix(i64),
    /// ISO-8601 / RFC 3339 timestamp string (e.g. `"2026-12-08T04:00:00Z"`).
    Iso(String),
}

impl SinceTimestamp {
    fn to_unix_secs(&self) -> Result<i64, VaultError> {
        match self {
            Self::Unix(ts) => Ok(*ts),
            Self::Iso(s) => DateTime::parse_from_rfc3339(s.trim())
                .map(|dt| dt.timestamp())
                .map_err(|e| {
                    VaultError::InvalidArgument(format!(
                        "invalid ISO-8601 'since' timestamp '{s}': {e}"
                    ))
                }),
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListActivityParams {
    /// Max number of recent activity entries to return (default 50, max 500).
    pub limit: Option<usize>,
    /// Filter to activity entries affecting this exact note path.
    pub path: Option<String>,
    /// Filter by actor (`mcp`, `web`, `api`).
    pub actor: Option<String>,
    /// Filter to entries at or after this timestamp (Unix seconds or ISO-8601 / RFC 3339 string).
    pub since: Option<SinceTimestamp>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListTrashParams {
    /// Max number of trashed items to return (default 50, max 500).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RestoreNoteParams {
    /// Trash path returned by `list_trash` or `delete_note` (e.g. `.bitop/trash/20261208T.../note.md`).
    pub trash_path: String,
    /// Include the full `Note` payload in the response (default false).
    #[serde(default)]
    pub include_full: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PurgeTrashItemParams {
    /// Exact `trash_path` from `list_trash` or `delete_note` to permanently remove.
    pub trash_path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EmptyTrashParams {
    /// Must be set to true to confirm permanently deleting all trashed notes.
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UnlinkedMentionsParams {
    /// Vault-relative path of the note to find unlinked mentions for.
    pub path: String,
    /// Max number of results (default 15, max 50).
    pub limit: Option<usize>,
}

// ---------- Prompt Input Parameters ----------

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SummarizeNotePromptParams {
    /// Vault-relative path of the note to summarize.
    pub path: String,
}

// ---------- Typed Structured Tool Outputs (with JSON Schema!) ----------

#[derive(Serialize, JsonSchema)]
struct VaultOverviewResponse {
    stats: VaultStats,
    para: ParaOverview,
}

#[derive(Serialize, JsonSchema)]
struct ListNotesResponse {
    /// Total number of notes matching the filter before pagination.
    total: usize,
    /// Number of notes returned in this page.
    returned: usize,
    /// Current pagination offset.
    offset: usize,
    /// True if more matching notes exist beyond this page.
    has_more: bool,
    /// Offset to pass for the next page when `has_more` is true.
    #[serde(skip_serializing_if = "Option::is_none")]
    next_offset: Option<usize>,
    notes: Vec<NoteSummary>,
}

#[derive(Serialize, JsonSchema)]
struct ListFoldersResponse {
    folders: Vec<FolderSummary>,
}

#[derive(Serialize, JsonSchema)]
struct ReadNoteResponse {
    path: String,
    title: String,
    revision: String,
    frontmatter: Map<String, Value>,
    tags: Vec<String>,
    aliases: Vec<String>,
    starred: bool,
    headings: Vec<Heading>,
    outgoing_links: Vec<NoteLink>,
    backlinks: Vec<Backlink>,
    modified_at: i64,
    modified_at_iso: String,
    size_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    section: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    truncated: bool,
}

#[derive(Serialize, JsonSchema)]
struct SearchNotesResponse {
    count: usize,
    hits: Vec<SearchHit>,
}

#[derive(Serialize, JsonSchema)]
struct BacklinksResponse {
    path: String,
    count: usize,
    backlinks: Vec<Backlink>,
}

#[derive(Serialize, JsonSchema)]
struct ListTagsResponse {
    count: usize,
    tags: Vec<TagCount>,
}

#[derive(Serialize, JsonSchema)]
struct NoteWriteResponse {
    path: String,
    title: String,
    revision: String,
    modified_at: i64,
    modified_at_iso: String,
    size_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    created: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    replacements: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<Note>,
}

#[derive(Serialize, JsonSchema)]
struct MoveWriteResponse {
    old_path: String,
    new_path: String,
    revision: String,
    updated_notes: Vec<String>,
    links_rewritten: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<Note>,
}

#[derive(Serialize, JsonSchema)]
struct RenameHeadingResponse {
    path: String,
    old_heading: String,
    new_heading: String,
    revision: String,
    updated_notes: Vec<String>,
    links_rewritten: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
struct ListActivityResponse {
    count: usize,
    entries: Vec<ActivityEntry>,
}

#[derive(Serialize, JsonSchema)]
struct ListTrashResponse {
    count: usize,
    items: Vec<TrashItem>,
}

#[derive(Serialize, JsonSchema)]
struct UnlinkedMentionsResponse {
    path: String,
    count: usize,
    mentions: Vec<SearchHit>,
}

fn default_true() -> bool {
    true
}

fn compact_write_resp(
    note: Note,
    include_full: bool,
    created: Option<bool>,
    replacements: Option<usize>,
) -> NoteWriteResponse {
    NoteWriteResponse {
        path: note.path.clone(),
        title: note.title.clone(),
        revision: note.revision.clone(),
        modified_at: note.modified_at,
        modified_at_iso: note.modified_at_iso.clone(),
        size_bytes: note.size_bytes,
        created,
        replacements,
        note: if include_full { Some(note) } else { None },
    }
}

#[tool_router]
impl BitopMcpServer {
    pub fn new(vault: Arc<Vault>) -> Self {
        Self {
            vault,
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
        }
    }

    #[tool(
        description = "Get vault statistics, PARA folder structure with note counts, and recent inbox items.",
        annotations(title = "Vault Overview", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<VaultOverviewResponse>()
    )]
    async fn vault_overview(&self) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let stats = vault.stats()?;
            let para = vault.para_overview()?;
            Ok(VaultOverviewResponse { stats, para })
        })
        .await
    }

    #[tool(
        description = "List all folders in the vault (including configured PARA buckets and nested subdirectories) with note counts.",
        annotations(title = "List Folders", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<ListFoldersResponse>()
    )]
    async fn list_folders(&self) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let folders = vault.list_folders()?;
            Ok(ListFoldersResponse { folders })
        })
        .await
    }

    #[tool(
        description = "List notes in the vault, optionally filtered by PARA category, folder, tag, or frontmatter.",
        annotations(title = "List Notes", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<ListNotesResponse>()
    )]
    async fn list_notes(
        &self,
        Parameters(p): Parameters<ListNotesParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let offset = p.offset.unwrap_or(0);
        if let Some(lim) = p.limit
            && (lim == 0 || lim > 1000)
        {
            return run_tool(|| -> bitop_core::VaultResult<ListNotesResponse> {
                Err(VaultError::InvalidArgument(
                    "limit must be between 1 and 1000".into(),
                ))
            })
            .await;
        }
        let filter = ListNotesFilter {
            folder: p.folder,
            category: p.category,
            tag: p.tag,
            frontmatter_key: p.frontmatter_key,
            frontmatter_value: p.frontmatter_value,
            limit: Some(p.limit.unwrap_or(100)),
            offset: Some(offset),
        };
        run_tool(move || {
            let (notes, total) = vault.list_notes_paged(&filter)?;
            let returned = notes.len();
            let has_more = offset.saturating_add(returned) < total;
            let next_offset = if has_more {
                Some(offset.saturating_add(returned))
            } else {
                None
            };
            Ok(ListNotesResponse {
                total,
                returned,
                offset,
                has_more,
                next_offset,
                notes,
            })
        })
        .await
    }

    #[tool(
        description = "Read a note's Markdown content (or a single heading section), parsed frontmatter, headings with file & body line numbers, outgoing links, backlinks, and revision hash.",
        annotations(title = "Read Note", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<ReadNoteResponse>()
    )]
    async fn read_note(
        &self,
        Parameters(p): Parameters<ReadNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            if p.section.is_none() && p.occurrence.is_some() {
                return Err(VaultError::InvalidArgument(
                    "occurrence can only be used when section is specified".into(),
                ));
            }
            let note = vault.read_note(&p.path)?;
            let mut truncated = false;
            let (body_opt, content_opt) = if let Some(ref sec) = p.section {
                let extracted = parser::extract_section_with_occurrence(
                    &note.path,
                    &note.content,
                    sec,
                    p.occurrence,
                    p.include_subsections,
                )?;
                if p.include_body {
                    let (sliced, was_trunc) = truncate_utf8(&extracted, p.max_bytes);
                    truncated = was_trunc;
                    (Some(sliced), None)
                } else {
                    (None, None)
                }
            } else if p.include_body {
                let (sliced_body, trunc_b) = truncate_utf8(&note.body, p.max_bytes);
                let (sliced_content, trunc_c) = truncate_utf8(&note.content, p.max_bytes);
                truncated = trunc_b || trunc_c;
                (Some(sliced_body), Some(sliced_content))
            } else {
                (None, None)
            };

            Ok(ReadNoteResponse {
                path: note.path,
                title: note.title,
                revision: note.revision,
                frontmatter: note.frontmatter,
                tags: note.tags,
                aliases: note.aliases,
                starred: note.starred,
                headings: note.headings,
                outgoing_links: note.outgoing_links,
                backlinks: note.backlinks,
                modified_at: note.modified_at,
                modified_at_iso: note.modified_at_iso,
                size_bytes: note.size_bytes,
                section: p.section,
                body: body_opt,
                content: content_opt,
                truncated,
            })
        })
        .await
    }

    #[tool(
        description = "Full-text search across note titles, aliases, tags, and bodies using SQLite FTS5. Supports \"exact phrase\", OR, -exclude, tag:foo, and path:folder operators. Filters apply before BM25 ranking and limit.",
        annotations(title = "Search Notes", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<SearchNotesResponse>()
    )]
    async fn search_notes(
        &self,
        Parameters(p): Parameters<SearchNotesParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let folder = p.folder.or_else(|| {
                p.category
                    .map(|c| vault.config().para.folder_for(c).to_string())
            });
            let hits = vault.search_notes(
                &p.query,
                folder.as_deref(),
                p.tag.as_deref(),
                p.limit.unwrap_or(20),
            )?;
            Ok(SearchNotesResponse {
                count: hits.len(),
                hits,
            })
        })
        .await
    }

    #[tool(
        description = "List all notes that link to a given note via [[wikilinks]] or relative Markdown links.",
        annotations(title = "Get Backlinks", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<BacklinksResponse>()
    )]
    async fn get_backlinks(
        &self,
        Parameters(p): Parameters<BacklinksParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let norm = bitop_core::normalize_note_path(&p.path)?;
            let backlinks = vault.get_backlinks(&norm)?;
            Ok(BacklinksResponse {
                path: norm,
                count: backlinks.len(),
                backlinks,
            })
        })
        .await
    }

    #[tool(
        description = "Traverse the note link graph (outgoing and incoming links) up to 1-3 hops from a starting note.",
        annotations(title = "Graph Neighbors", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<GraphNeighbors>()
    )]
    async fn get_graph_neighbors(
        &self,
        Parameters(p): Parameters<GraphNeighborsParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let depth = p.depth.unwrap_or(1);
        run_tool(move || vault.get_graph_neighbors(&p.path, depth)).await
    }

    #[tool(
        description = "List all tags used in the vault along with note counts.",
        annotations(title = "List Tags", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<ListTagsResponse>()
    )]
    async fn list_tags(&self) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let tags = vault.list_tags()?;
            Ok(ListTagsResponse {
                count: tags.len(),
                tags,
            })
        })
        .await
    }

    #[tool(
        description = "Create a new Markdown note at a vault-relative path inside a PARA folder, optionally merging YAML frontmatter. Rejects absolute paths and invalid YAML frontmatter.",
        annotations(title = "Create Note", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn create_note(
        &self,
        Parameters(p): Parameters<CreateNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let norm = bitop_core::normalize_note_path(&p.path)?;
            if vault.config().para.enabled && !norm.contains('/') && !p.allow_root {
                return Err(VaultError::InvalidArgument(
                    "vault-root notes are discouraged when PARA is enabled; place the note in a PARA folder (e.g. '00-inbox/' or '10-projects/') or pass allow_root=true".into(),
                ));
            }
            let (note, created) = vault.create_note_checked_with_status(
                &norm,
                &p.content,
                p.frontmatter.as_ref(),
                p.overwrite,
                p.expected_revision.as_deref(),
                p.overwrite && !p.force,
            )?;
            let _ = vault.record_activity(
                "mcp",
                if created { "create_note" } else { "update_note" },
                Some(&note.path),
                &format!("{} '{}'", if created { "Created" } else { "Overwrote" }, note.title),
            );
            Ok(compact_write_resp(note, p.include_full, Some(created), None))
        })
        .await
    }

    #[tool(
        description = "Replace the full Markdown content of an existing note. Requires expected_revision from read_note (unless force=true) to prevent overwriting concurrent edits.",
        annotations(title = "Update Note", read_only_hint = false, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn update_note(
        &self,
        Parameters(p): Parameters<UpdateNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            if p.expected_revision.is_none() && !p.force {
                return Err(VaultError::InvalidArgument(
                    "expected_revision from read_note is required for update_note (or pass force=true to overwrite blindly)".into(),
                ));
            }
            let (note, changed) =
                vault.update_note_with_status(&p.path, &p.content, p.expected_revision.as_deref())?;
            if changed {
                let _ = vault.record_activity(
                    "mcp",
                    "update_note",
                    Some(&note.path),
                    &format!("Updated '{}'", note.title),
                );
            }
            Ok(compact_write_resp(note, p.include_full, None, None))
        })
        .await
    }

    #[tool(
        description = "Perform an exact literal find-and-replace inside a note with expected match count verification and optimistic concurrency.",
        annotations(title = "Replace Text", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn replace_text(
        &self,
        Parameters(p): Parameters<ReplaceTextParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            if p.expected_revision.is_none() && !p.force {
                return Err(VaultError::InvalidArgument(
                    "expected_revision from read_note is required for replace_text (or pass force=true)".into(),
                ));
            }
            let res = vault.replace_text(
                &p.path,
                &p.old_text,
                &p.new_text,
                p.expected_count,
                p.expected_revision.as_deref(),
            )?;
            let _ = vault.record_activity(
                "mcp",
                "replace_text",
                Some(&res.path),
                &format!("Replaced {} occurrence(s) in '{}'", res.replacements, res.note.title),
            );
            Ok(compact_write_resp(
                res.note,
                p.include_full,
                None,
                Some(res.replacements),
            ))
        })
        .await
    }

    #[tool(
        description = "Edit a specific Markdown heading section (ATX or Setext; supports hierarchical paths like 'Work > Tasks' and occurrence disambiguation). By default, replace preserves child subsections unless include_subsections=true (verbatim or full-child round-trips update in place without duplicating or deleting children; partial child overlap or same-level heading injection is rejected unless include_subsections=true). Container prefixes (blockquotes, list/footnote indents) are preserved automatically; start Append with '\\n\\n' or end Prepend with '\\n\\n' for an explicit paragraph break.",
        annotations(title = "Edit Section", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn edit_section(
        &self,
        Parameters(p): Parameters<EditSectionParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let heading = p.heading.clone();
            let opts = EditSectionOptions {
                mode: p.mode,
                create_if_missing: p.create_if_missing,
                include_subsections: p.include_subsections,
                occurrence: p.occurrence,
            };
            let (note, changed) = vault.edit_section_with_options_and_status(
                &p.path,
                &p.heading,
                &p.content,
                &opts,
                p.expected_revision.as_deref(),
            )?;
            if changed {
                let _ = vault.record_activity(
                    "mcp",
                    "edit_section",
                    Some(&note.path),
                    &format!("Edited section '{heading}' in '{}'", note.title),
                );
            }
            Ok(compact_write_resp(note, p.include_full, None, None))
        })
        .await
    }

    #[tool(
        description = "Rename a heading inside a note and optionally rewrite [[wikilink#Old Heading]] and relative Markdown [label](note.md#Old%20Heading) links across the vault.",
        annotations(title = "Rename Heading", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<RenameHeadingResponse>()
    )]
    async fn rename_heading(
        &self,
        Parameters(p): Parameters<RenameHeadingParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let res = vault.rename_heading(
                &p.path,
                &p.heading,
                &p.new_heading,
                p.occurrence,
                p.update_links,
                p.expected_revision.as_deref(),
            )?;
            let _ = vault.record_activity(
                "mcp",
                "rename_heading",
                Some(&res.path),
                &format!(
                    "Renamed heading '{}' -> '{}' ({} links rewritten)",
                    res.old_heading, res.new_heading, res.links_rewritten
                ),
            );
            Ok(RenameHeadingResponse {
                path: res.path,
                old_heading: res.old_heading,
                new_heading: res.new_heading,
                revision: res.note.revision,
                updated_notes: res.updated_notes,
                links_rewritten: res.links_rewritten,
                warnings: res.warnings,
            })
        })
        .await
    }

    #[tool(
        description = "Append Markdown text to the end of a note.",
        annotations(title = "Append To Note", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn append_to_note(
        &self,
        Parameters(p): Parameters<AppendToNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let note = vault.append_to_note(
                &p.path,
                &p.text,
                p.expected_revision.as_deref(),
                p.create_if_missing,
            )?;
            let _ = vault.record_activity(
                "mcp",
                "append_to_note",
                Some(&note.path),
                &format!("Appended to '{}'", note.title),
            );
            Ok(compact_write_resp(note, p.include_full, None, None))
        })
        .await
    }

    #[tool(
        description = "Update or remove YAML frontmatter fields on a note without modifying its Markdown body (preserves existing key order).",
        annotations(title = "Update Frontmatter", read_only_hint = false, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn update_frontmatter(
        &self,
        Parameters(p): Parameters<UpdateFrontmatterParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let note = vault.update_frontmatter(
                &p.path,
                &p.set,
                &p.remove,
                p.expected_revision.as_deref(),
            )?;
            let _ = vault.record_activity(
                "mcp",
                "update_frontmatter",
                Some(&note.path),
                &format!("Updated frontmatter on '{}'", note.title),
            );
            Ok(compact_write_resp(note, p.include_full, None, None))
        })
        .await
    }

    #[tool(
        description = "Move or rename a note (with optional expected_revision guard) and rewrite incoming [[wikilinks]] plus incoming and outgoing relative Markdown links outside code blocks.",
        annotations(title = "Move Note", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<MoveWriteResponse>()
    )]
    async fn move_note(
        &self,
        Parameters(p): Parameters<MoveNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool_for("move_note", move || {
            let res = vault.move_note_checked(
                &p.old_path,
                &p.new_path,
                p.rewrite_links,
                p.expected_revision.as_deref(),
            )?;
            let _ = vault.record_activity(
                "mcp",
                "move_note",
                Some(&res.new_path),
                &format!(
                    "Moved '{}' -> '{}' ({} links rewritten)",
                    res.old_path, res.new_path, res.links_rewritten
                ),
            );
            Ok(MoveWriteResponse {
                old_path: res.old_path,
                new_path: res.new_path,
                revision: res.note.revision.clone(),
                updated_notes: res.updated_notes,
                links_rewritten: res.links_rewritten,
                note: if p.include_full { Some(res.note) } else { None },
            })
        })
        .await
    }

    #[tool(
        description = "Delete a note (moves to a unique no-clobber path in .bitop/trash/ by default unless permanent=true). Permanent delete requires expected_revision or force=true.",
        annotations(title = "Delete Note", read_only_hint = false, destructive_hint = true, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<DeleteNoteResult>()
    )]
    async fn delete_note(
        &self,
        Parameters(p): Parameters<DeleteNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            if p.permanent && p.expected_revision.is_none() && !p.force {
                return Err(VaultError::InvalidArgument(
                    "permanent deletion requires expected_revision from read_note (or force=true)".into(),
                ));
            }
            let res = vault.delete_note_checked(
                &p.path,
                p.permanent,
                p.expected_revision.as_deref(),
            )?;
            let summary = if res.permanent {
                format!("Permanently deleted '{}'", res.title)
            } else {
                format!("Moved '{}' to trash", res.title)
            };
            let _ = vault.record_activity("mcp", "delete_note", Some(&res.path), &summary);
            Ok(res)
        })
        .await
    }

    #[tool(
        description = "Quickly capture a new note into the PARA Inbox folder with timestamp, tags, and status=inbox metadata.",
        annotations(title = "Capture Inbox", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn capture_inbox(
        &self,
        Parameters(p): Parameters<CaptureInboxParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let note = vault.capture_inbox(&p.title, &p.content, &p.tags, p.source.as_deref())?;
            let _ = vault.record_activity(
                "mcp",
                "capture_inbox",
                Some(&note.path),
                &format!("Captured '{}' to inbox", note.title),
            );
            Ok(compact_write_resp(note, p.include_full, Some(true), None))
        })
        .await
    }

    #[tool(
        description = "Archive a note into the PARA Archive folder, atomically stamping status=archived + archived_at and rewriting incoming [[wikilinks]] plus incoming and outgoing relative Markdown links.",
        annotations(title = "Archive Note", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<MoveWriteResponse>()
    )]
    async fn archive_note(
        &self,
        Parameters(p): Parameters<ArchiveNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let res = vault.archive_note_checked(
                &p.path,
                p.rewrite_links,
                p.expected_revision.as_deref(),
            )?;
            let _ = vault.record_activity(
                "mcp",
                "archive_note",
                Some(&res.new_path),
                &format!("Archived '{}' -> '{}'", res.old_path, res.new_path),
            );
            Ok(MoveWriteResponse {
                old_path: res.old_path,
                new_path: res.new_path,
                revision: res.note.revision.clone(),
                updated_notes: res.updated_notes,
                links_rewritten: res.links_rewritten,
                note: if p.include_full { Some(res.note) } else { None },
            })
        })
        .await
    }

    #[tool(
        description = "Atomically get, create, or append to a daily note (defaults to today in the server's local timezone).",
        annotations(title = "Daily Note", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn daily_note(
        &self,
        Parameters(p): Parameters<DailyNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let had_append = p.append.as_deref().is_some_and(|s| !s.trim().is_empty());
            let (note, created) = vault.daily_note_with_status(
                p.date.as_deref(),
                p.folder.as_deref(),
                p.append.as_deref(),
            )?;
            if created || had_append {
                let summary = match (created, had_append) {
                    (true, true) => format!("Created and updated daily note '{}'", note.title),
                    (true, false) => format!("Created daily note '{}'", note.title),
                    (false, true) => format!("Appended to daily note '{}'", note.title),
                    (false, false) => unreachable!(),
                };
                let _ = vault.record_activity("mcp", "daily_note", Some(&note.path), &summary);
            }
            Ok(compact_write_resp(note, p.include_full, Some(created), None))
        })
        .await
    }

    #[tool(
        description = "List recent agent and user activity events recorded in the vault, optionally filtered by path, actor, or Unix timestamp.",
        annotations(title = "List Activity", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<ListActivityResponse>()
    )]
    async fn list_activity(
        &self,
        Parameters(p): Parameters<ListActivityParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let since = match p.since {
                Some(ref s) => Some(s.to_unix_secs()?),
                None => None,
            };
            let filter = ActivityFilter {
                limit: p.limit,
                path: p.path,
                actor: p.actor,
                since,
            };
            let entries = vault.list_activity_filtered(&filter)?;
            Ok(ListActivityResponse {
                count: entries.len(),
                entries,
            })
        })
        .await
    }

    #[tool(
        description = "List soft-deleted notes currently in .bitop/trash/ that can be restored or purged.",
        annotations(title = "List Trash", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<ListTrashResponse>()
    )]
    async fn list_trash(
        &self,
        Parameters(p): Parameters<ListTrashParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            let mut items = vault.list_trash()?;
            let limit = p.limit.unwrap_or(50).clamp(1, 500);
            items.truncate(limit);
            Ok(ListTrashResponse {
                count: items.len(),
                items,
            })
        })
        .await
    }

    #[tool(
        description = "Restore a soft-deleted note from .bitop/trash/ back into the vault (never clobbers an existing note).",
        annotations(title = "Restore Note", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<NoteWriteResponse>()
    )]
    async fn restore_note(
        &self,
        Parameters(p): Parameters<RestoreNoteParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool_for("restore_note", move || {
            let note = vault.restore_trash(&p.trash_path)?;
            let _ = vault.record_activity(
                "mcp",
                "restore_note",
                Some(&note.path),
                &format!("Restored '{}'", note.title),
            );
            Ok(compact_write_resp(note, p.include_full, None, None))
        })
        .await
    }

    #[tool(
        description = "Permanently delete a single trashed note from .bitop/trash/ without restoring it first.",
        annotations(title = "Purge Trash Item", read_only_hint = false, destructive_hint = true, idempotent_hint = false, open_world_hint = false),
        output_schema = schema_for_output::<PurgeTrashResult>()
    )]
    async fn purge_trash_item(
        &self,
        Parameters(p): Parameters<PurgeTrashItemParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool_for("purge_trash_item", move || {
            let res = vault.purge_trash_item(&p.trash_path)?;
            let label = res
                .purged_titles
                .first()
                .cloned()
                .unwrap_or_else(|| p.trash_path.clone());
            let _ = vault.record_activity(
                "mcp",
                "purge_trash_item",
                None,
                &format!("Permanently deleted '{label}'"),
            );
            Ok(res)
        })
        .await
    }

    #[tool(
        description = "Permanently delete all soft-deleted notes currently in .bitop/trash/. Requires confirm=true.",
        annotations(title = "Empty Trash", read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<PurgeTrashResult>()
    )]
    async fn empty_trash(
        &self,
        Parameters(p): Parameters<EmptyTrashParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        run_tool(move || {
            if !p.confirm {
                return Err(VaultError::InvalidArgument(
                    "empty_trash permanently destroys all trashed notes; pass confirm=true to proceed".into(),
                ));
            }
            let res = vault.empty_trash()?;
            let _ = vault.record_activity(
                "mcp",
                "empty_trash",
                None,
                &format!("Emptied trash ({} item(s))", res.purged_count),
            );
            Ok(res)
        })
        .await
    }

    #[tool(
        description = "Find notes that mention a target note's title or aliases as whole-word phrases in Markdown prose (excluding code blocks and existing links).",
        annotations(title = "Find Unlinked Mentions", read_only_hint = true, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = schema_for_output::<UnlinkedMentionsResponse>()
    )]
    async fn find_unlinked_mentions(
        &self,
        Parameters(p): Parameters<UnlinkedMentionsParams>,
    ) -> Result<CallToolResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let limit = p.limit.unwrap_or(15);
        run_tool(move || {
            let norm = bitop_core::normalize_note_path(&p.path)?;
            let mentions = vault.find_unlinked_mentions(&norm, limit)?;
            Ok(UnlinkedMentionsResponse {
                path: norm,
                count: mentions.len(),
                mentions,
            })
        })
        .await
    }
}

#[prompt_router]
impl BitopMcpServer {
    #[prompt(
        name = "triage_inbox",
        description = "Review recent PARA Inbox notes and propose moves to Projects, Areas, Resources, or Archive."
    )]
    async fn triage_inbox(&self) -> Result<GetPromptResult, McpError> {
        let vault = Arc::clone(&self.vault);
        let overview = run_blocking_protocol(move || vault.para_overview()).await?;
        let inbox_summary = if overview.recent_inbox.is_empty() {
            "Inbox is currently empty.".to_string()
        } else {
            overview
                .recent_inbox
                .iter()
                .map(|n| format!("- `{}` — {}", n.path, n.title))
                .collect::<Vec<_>>()
                .join("\n")
        };

        Ok(GetPromptResult::new(vec![PromptMessage::new_text(
            Role::User,
            format!(
                "Please triage my PARA Inbox in `bitop-notes`.\n\nCurrent inbox items:\n{inbox_summary}\n\nFor each item, call `read_note` to inspect it, suggest the best PARA destination (`10-projects/`, `20-areas/`, `30-resources/`, `people/`, or `40-archive/`), suggest helpful `[[wikilinks]]` and tags, and ask before moving."
            ),
        )])
        .with_description("Guided PARA Inbox triage workflow"))
    }

    #[prompt(
        name = "weekly_review",
        description = "Generate a structured weekly review from recent vault activity, inbox backlog, and active projects."
    )]
    async fn weekly_review(&self) -> Result<GetPromptResult, McpError> {
        Ok(GetPromptResult::new(vec![PromptMessage::new_text(
            Role::User,
            "Run a PARA Weekly Review of my vault:\n1. Call `vault_overview` and `list_activity` (last 50 events).\n2. Summarize what changed this week across Projects and Areas.\n3. Highlight stale Inbox notes that need triage and completed Projects that can be archived with `archive_note`.\n4. Draft a concise weekly summary I can append to today's daily note via `daily_note`.",
        )])
        .with_description("Weekly PARA vault review"))
    }

    #[prompt(
        name = "daily_plan",
        description = "Inspect today's daily note and recent active projects to build a focused daily plan."
    )]
    async fn daily_plan(&self) -> Result<GetPromptResult, McpError> {
        Ok(GetPromptResult::new(vec![PromptMessage::new_text(
            Role::User,
            "Help me plan today:\n1. Call `daily_note` (without append) to inspect today's note.\n2. Call `list_notes(category: \"projects\")` to check active projects.\n3. Propose 3 high-priority tasks for today and offer to append them to today's daily note.",
        )])
        .with_description("Daily planning workflow"))
    }

    #[prompt(
        name = "summarize_note",
        description = "Read a note, summarize key points, and surface unlinked mentions or related notes."
    )]
    async fn summarize_note(
        &self,
        Parameters(p): Parameters<SummarizeNotePromptParams>,
    ) -> Result<GetPromptResult, McpError> {
        Ok(GetPromptResult::new(vec![PromptMessage::new_text(
            Role::User,
            format!(
                "Summarize `{}`:\n1. Call `read_note` on `{}`.\n2. Call `find_unlinked_mentions` and `get_graph_neighbors` for `{}`.\n3. Provide a concise 3-5 bullet summary, open action items, and recommended `[[wikilinks]]`.",
                p.path, p.path, p.path
            ),
        )])
        .with_description("Note synthesis and link discovery"))
    }
}

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for BitopMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_prompts()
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
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        const PAGE_SIZE: usize = 100;
        let offset = match request.and_then(|r| r.cursor) {
            None => 0usize,
            Some(c) => c
                .strip_prefix("offset:")
                .and_then(|n| n.parse::<usize>().ok())
                .ok_or_else(|| {
                    McpError::invalid_params(
                        format!("invalid pagination cursor '{c}' (expected 'offset:<number>')"),
                        None,
                    )
                })?,
        };

        let vault = Arc::clone(&self.vault);
        let notes = run_blocking_protocol(move || {
            vault.list_notes(&ListNotesFilter {
                limit: Some(PAGE_SIZE + 1),
                offset: Some(offset),
                ..Default::default()
            })
        })
        .await?;

        let has_more = notes.len() > PAGE_SIZE;
        let page_notes = notes.into_iter().take(PAGE_SIZE);

        let mut resources = Vec::with_capacity(PAGE_SIZE + 1);
        if offset == 0 {
            resources.push(
                Resource::new("vault:///overview", "vault-overview")
                    .with_title("Vault Overview & PARA Summary")
                    .with_mime_type("application/json"),
            );
        }

        for note in page_notes {
            let encoded_uri = format!("note:///{}", encode_note_uri_path(&note.path));
            resources.push(
                Resource::new(encoded_uri, note.path.clone())
                    .with_title(note.title)
                    .with_mime_type("text/markdown")
                    .with_size(note.size_bytes),
            );
        }

        let mut result = ListResourcesResult::with_all_items(resources);
        if has_more {
            result.next_cursor = Some(format!("offset:{}", offset + PAGE_SIZE));
        }
        Ok(result)
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        let templates = vec![
            ResourceTemplate::new("note:///{+path}", "vault-note")
                .with_title("Vault Markdown Note")
                .with_description("Read any Markdown note in the vault by its relative path (RFC 6570 reserved expansion).")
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
            let overview = run_blocking_protocol(move || {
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

        let Some(raw_path) = uri.strip_prefix("note:///") else {
            return Err(McpError::invalid_params(
                format!("unsupported resource URI: {uri}"),
                None,
            ));
        };
        let decoded = percent_decode_str(raw_path)
            .decode_utf8()
            .map_err(|e| McpError::invalid_params(format!("invalid percent-encoding: {e}"), None))?
            .into_owned();
        let note = run_blocking_protocol(move || vault.read_note(&decoded)).await?;
        let content = ResourceContents::TextResourceContents {
            uri: format!("note:///{}", encode_note_uri_path(&note.path)),
            mime_type: Some("text/markdown".into()),
            text: note.content,
            meta: None,
        };
        Ok(ReadResourceResponse::Complete(ReadResourceResult::new(vec![
            content,
        ])))
    }
}

fn encode_note_uri_path(path: &str) -> String {
    path.split('/')
        .map(|seg| utf8_percent_encode(seg, PATH_SEGMENT_ENCODE_SET).to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn truncate_utf8(s: &str, max_bytes: Option<usize>) -> (String, bool) {
    let Some(limit) = max_bytes else {
        return (s.to_string(), false);
    };
    if s.len() <= limit {
        return (s.to_string(), false);
    }
    let mut end = limit;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (s[..end].to_string(), true)
}

/// Run a vault tool operation on the blocking pool.
/// Domain errors return `CallToolResult::error(...)` (`isError: true`, NO `structuredContent`)
/// containing machine-readable JSON text so strict schema-validating MCP clients never throw
/// when validating `structuredContent` against a tool's success `outputSchema`.
async fn run_tool<F, T>(f: F) -> Result<CallToolResult, McpError>
where
    F: FnOnce() -> Result<T, VaultError> + Send + 'static,
    T: Serialize + Send + 'static,
{
    run_tool_for("", f).await
}

async fn run_tool_for<F, T>(tool_name: &'static str, f: F) -> Result<CallToolResult, McpError>
where
    F: FnOnce() -> Result<T, VaultError> + Send + 'static,
    T: Serialize + Send + 'static,
{
    let joined = tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| McpError::internal_error(format!("worker task failed: {e}"), None))?;

    match joined {
        Ok(val) => {
            let json_val = serde_json::to_value(&val).map_err(|e| {
                McpError::internal_error(format!("failed to serialize result: {e}"), None)
            })?;
            Ok(CallToolResult::structured(json_val))
        }
        Err(err) => Ok(vault_error_to_tool_result(tool_name, err)),
    }
}

fn vault_error_to_tool_result(tool_name: &str, err: VaultError) -> CallToolResult {
    let payload = match err {
        VaultError::RevisionConflict {
            ref path,
            ref expected,
            ref actual,
        } => serde_json::json!({
            "error": "revision_conflict",
            "message": err.to_string(),
            "path": path,
            "expected_revision": expected,
            "current_revision": actual,
            "hint": "Call read_note to inspect the latest content and revision before retrying."
        }),
        VaultError::NotFound(ref path) => {
            let hint = if matches!(tool_name, "restore_note" | "purge_trash_item") {
                "Call list_trash to inspect available trashed items."
            } else {
                "Verify the path with list_notes or search_notes."
            };
            serde_json::json!({
                "error": "not_found",
                "message": err.to_string(),
                "path": path,
                "hint": hint
            })
        }
        VaultError::AlreadyExists(ref path) => {
            let hint = if tool_name == "move_note" {
                "Choose a different new_path or delete/move the destination note first."
            } else {
                "Call read_note and update_note, or pass overwrite=true with expected_revision."
            };
            serde_json::json!({
                "error": "already_exists",
                "message": err.to_string(),
                "path": path,
                "hint": hint
            })
        }
        VaultError::SectionNotFound {
            ref path,
            ref heading,
            ref available,
            ..
        } => {
            let hint = if tool_name == "edit_section" {
                "Use one of available_headings or pass create_if_missing=true."
            } else {
                "Use one of available_headings from the note."
            };
            serde_json::json!({
                "error": "section_not_found",
                "message": err.to_string(),
                "path": path,
                "heading": heading,
                "available_headings": available,
                "hint": hint
            })
        }
        VaultError::AmbiguousHeading {
            ref path,
            ref heading,
            count,
            ref candidates,
            ..
        } => serde_json::json!({
            "error": "ambiguous_heading",
            "message": err.to_string(),
            "path": path,
            "heading": heading,
            "match_count": count,
            "candidates": candidates,
            "hint": "Disambiguate using a hierarchical heading path ('Parent > Child') or 1-based occurrence."
        }),
        VaultError::TextReplaceMismatch {
            ref path,
            expected,
            found,
        } => serde_json::json!({
            "error": "text_replace_mismatch",
            "message": err.to_string(),
            "path": path,
            "expected_count": expected,
            "found_count": found,
            "hint": "Provide more surrounding context in old_text or set expected_count to match."
        }),
        VaultError::InvalidPath(ref path, ref reason) => serde_json::json!({
            "error": "invalid_path",
            "message": err.to_string(),
            "path": path,
            "reason": reason,
            "hint": "Use a relative path without leading '/', '..', or hidden segments."
        }),
        VaultError::InvalidFrontmatter(ref detail) => serde_json::json!({
            "error": "invalid_frontmatter",
            "message": err.to_string(),
            "detail": detail,
            "hint": "Ensure YAML frontmatter between '---' delimiters is a valid YAML mapping."
        }),
        VaultError::InvalidArgument(ref detail) => serde_json::json!({
            "error": "invalid_argument",
            "message": detail,
        }),
        other => serde_json::json!({
            "error": "internal_error",
            "message": other.to_string(),
        }),
    };
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
    CallToolResult::error(vec![ContentBlock::text(text)])
}

async fn run_blocking_protocol<F, T>(f: F) -> Result<T, McpError>
where
    F: FnOnce() -> Result<T, VaultError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| McpError::internal_error(format!("worker task failed: {e}"), None))?
        .map_err(|err| match err {
            VaultError::NotFound(_) => McpError::resource_not_found(err.to_string(), None),
            VaultError::InvalidPath(_, _)
            | VaultError::InvalidFrontmatter(_)
            | VaultError::InvalidArgument(_) => McpError::invalid_params(err.to_string(), None),
            other => McpError::internal_error(other.to_string(), None),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

    fn test_server() -> (std::path::PathBuf, BitopMcpServer) {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "bitop-mcp-unit-test-{}-{}-{}",
            std::process::id(),
            seq,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = Vault::open(&dir).expect("open test vault");
        (dir, BitopMcpServer::new(vault))
    }

    #[tokio::test]
    async fn list_notes_validates_limit_bounds_and_returns_true_pagination() {
        let (dir, srv) = test_server();
        for i in 0..3 {
            srv.vault
                .create_note(
                    &format!("00-inbox/n{i}.md"),
                    &format!("# Note {i}\nBody.\n"),
                    None,
                    false,
                )
                .unwrap();
        }

        // limit: 0 -> isError: true, NO structuredContent
        let zero = srv
            .list_notes(Parameters(ListNotesParams {
                category: None,
                folder: None,
                tag: None,
                frontmatter_key: None,
                frontmatter_value: None,
                limit: Some(0),
                offset: None,
            }))
            .await
            .unwrap();
        assert_eq!(zero.is_error, Some(true));
        assert!(zero.structured_content.is_none());

        // limit: 1001 -> isError: true, NO structuredContent
        let too_high = srv
            .list_notes(Parameters(ListNotesParams {
                category: None,
                folder: None,
                tag: None,
                frontmatter_key: None,
                frontmatter_value: None,
                limit: Some(1001),
                offset: None,
            }))
            .await
            .unwrap();
        assert_eq!(too_high.is_error, Some(true));
        assert!(too_high.structured_content.is_none());

        // limit: 2 -> structuredContent with total: 3, returned: 2, has_more: true, next_offset: 2
        let page1 = srv
            .list_notes(Parameters(ListNotesParams {
                category: None,
                folder: None,
                tag: None,
                frontmatter_key: None,
                frontmatter_value: None,
                limit: Some(2),
                offset: Some(0),
            }))
            .await
            .unwrap();
        assert_ne!(page1.is_error, Some(true));
        let sc = page1.structured_content.expect("structuredContent");
        assert_eq!(sc["total"], 3);
        assert_eq!(sc["returned"], 2);
        assert_eq!(sc["has_more"], true);
        assert_eq!(sc["next_offset"], 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn mcp_errors_omit_structured_content_and_include_hints() {
        let (dir, srv) = test_server();
        let res = srv
            .move_note(Parameters(MoveNoteParams {
                old_path: "00-inbox/missing.md".into(),
                new_path: "10-projects/missing.md".into(),
                rewrite_links: true,
                expected_revision: None,
                include_full: false,
            }))
            .await
            .unwrap();
        assert_eq!(res.is_error, Some(true));
        assert!(res.structured_content.is_none());
        let txt = format!("{:?}", res.content);
        assert!(txt.contains("not_found"));
        assert!(txt.contains("hint"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
