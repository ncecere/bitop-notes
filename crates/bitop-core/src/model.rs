use crate::config::ParaCategory;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub fn unix_to_iso(ts: i64) -> String {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    /// 1-based line number from the start of the `.md` file (including frontmatter).
    pub line: usize,
    /// Explicit alias for `line` (1-based from start of file).
    #[serde(default)]
    pub file_line: usize,
    /// 1-based line number from the start of the Markdown body (after frontmatter).
    #[serde(default)]
    pub body_line: usize,
    /// Hierarchical path (e.g. `Tasks > Backend`) for disambiguating duplicate headings.
    #[serde(default)]
    pub heading_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NoteLink {
    /// Raw link target as written in Markdown (e.g. `projects/alpha` or `Alpha`).
    pub target_raw: String,
    /// Resolved vault-relative note path if the target exists in the vault.
    pub target_path: Option<String>,
    /// Optional alias text (e.g. `[[target|alias]]`).
    pub alias: Option<String>,
    /// Optional heading anchor (e.g. `[[target#Heading]]`).
    pub heading: Option<String>,
    /// Internal flag distinguishing standard Markdown relative links from `[[wikilinks]]`.
    #[serde(skip)]
    pub is_markdown: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NoteSummary {
    pub path: String,
    pub title: String,
    pub revision: String,
    pub tags: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub starred: bool,
    pub frontmatter: Map<String, Value>,
    pub modified_at: i64,
    #[serde(default)]
    pub modified_at_iso: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Note {
    pub path: String,
    pub title: String,
    pub revision: String,
    pub content: String,
    pub body: String,
    pub frontmatter: Map<String, Value>,
    pub tags: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub starred: bool,
    pub headings: Vec<Heading>,
    pub outgoing_links: Vec<NoteLink>,
    pub backlinks: Vec<Backlink>,
    pub modified_at: i64,
    #[serde(default)]
    pub modified_at_iso: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct Backlink {
    pub source_path: String,
    pub source_title: String,
    pub alias: Option<String>,
    pub heading: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub tags: Vec<String>,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TagCount {
    pub tag: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FolderSummary {
    pub folder: String,
    pub note_count: usize,
    pub para_category: Option<ParaCategory>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GraphNode {
    pub path: String,
    pub title: String,
    pub depth: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
    pub alias: Option<String>,
    pub heading: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GraphNeighbors {
    pub root: String,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct VaultGraphNode {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub degree: usize,
    pub starred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct VaultGraph {
    pub nodes: Vec<VaultGraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SectionEditMode {
    /// Replace the section body while preserving the heading line (and child subsections by default).
    #[default]
    Replace,
    /// Append content to the end of the section.
    Append,
    /// Insert content immediately after the heading line.
    Prepend,
}

#[derive(Debug, Clone, Default)]
pub struct EditSectionOptions {
    pub mode: SectionEditMode,
    pub create_if_missing: bool,
    /// When false (default), `Replace` preserves nested child subsections (`###` under `##`)
    /// and replaces only the section's own intro body before the first child heading.
    /// Set true to replace the entire subtree until the next sibling/parent heading.
    pub include_subsections: bool,
    /// Optional 1-based occurrence index to disambiguate duplicate headings.
    pub occurrence: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct ListNotesFilter {
    pub folder: Option<String>,
    pub category: Option<ParaCategory>,
    pub tag: Option<String>,
    pub frontmatter_key: Option<String>,
    pub frontmatter_value: Option<String>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct ActivityFilter {
    pub limit: Option<usize>,
    pub path: Option<String>,
    pub actor: Option<String>,
    pub since: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ParaBucketSummary {
    pub category: ParaCategory,
    pub folder: String,
    pub note_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ParaOverview {
    pub enabled: bool,
    pub buckets: Vec<ParaBucketSummary>,
    pub recent_inbox: Vec<NoteSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MoveNoteResult {
    pub old_path: String,
    pub new_path: String,
    pub updated_notes: Vec<String>,
    pub links_rewritten: usize,
    pub note: Note,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DeleteNoteResult {
    pub path: String,
    #[serde(default)]
    pub title: String,
    /// Standardized trash identifier (pass directly to `restore_note` or `purge_trash_item`).
    pub trash_path: Option<String>,
    pub permanent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TrashItem {
    pub trash_path: String,
    pub original_path: String,
    pub trashed_at: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PurgeTrashResult {
    pub purged_count: usize,
    pub purged_paths: Vec<String>,
    #[serde(default)]
    pub purged_titles: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReplaceTextResult {
    pub path: String,
    pub replacements: usize,
    pub note: Note,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RenameHeadingResult {
    pub path: String,
    pub old_heading: String,
    pub new_heading: String,
    pub updated_notes: Vec<String>,
    pub links_rewritten: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub note: Note,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct VaultStats {
    pub vault_path: String,
    pub note_count: usize,
    pub tag_count: usize,
    pub link_count: usize,
    pub unresolved_link_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ActivityEntry {
    pub id: i64,
    pub timestamp: i64,
    #[serde(default)]
    pub timestamp_iso: String,
    pub actor: String,
    pub action: String,
    pub path: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VaultEvent {
    NoteUpserted { path: String, revision: String },
    NoteDeleted { path: String },
    NoteMoved { old_path: String, new_path: String },
    Reindexed { note_count: usize },
    ActivityLogged { entry: ActivityEntry },
}
