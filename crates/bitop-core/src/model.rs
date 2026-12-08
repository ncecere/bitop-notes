use crate::config::ParaCategory;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteLink {
    /// Raw link target as written in Markdown (e.g. `projects/alpha` or `Alpha`).
    pub target_raw: String,
    /// Resolved vault-relative note path if the target exists in the vault.
    pub target_path: Option<String>,
    /// Optional alias text (e.g. `[[target|alias]]`).
    pub alias: Option<String>,
    /// Optional heading anchor (e.g. `[[target#Heading]]`).
    pub heading: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteSummary {
    pub path: String,
    pub title: String,
    pub revision: String,
    pub tags: Vec<String>,
    pub frontmatter: Map<String, Value>,
    pub modified_at: i64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub path: String,
    pub title: String,
    pub revision: String,
    pub content: String,
    pub body: String,
    pub frontmatter: Map<String, Value>,
    pub tags: Vec<String>,
    pub headings: Vec<Heading>,
    pub outgoing_links: Vec<NoteLink>,
    pub backlinks: Vec<Backlink>,
    pub modified_at: i64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Backlink {
    pub source_path: String,
    pub source_title: String,
    pub alias: Option<String>,
    pub heading: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub tags: Vec<String>,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagCount {
    pub tag: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNode {
    pub path: String,
    pub title: String,
    pub depth: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
    pub alias: Option<String>,
    pub heading: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphNeighbors {
    pub root: String,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SectionEditMode {
    /// Replace the body under the heading while preserving the heading line.
    #[default]
    Replace,
    /// Append content to the end of the section (before the next sibling/parent heading).
    Append,
    /// Insert content immediately after the heading line.
    Prepend,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParaBucketSummary {
    pub category: ParaCategory,
    pub folder: String,
    pub note_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParaOverview {
    pub enabled: bool,
    pub buckets: Vec<ParaBucketSummary>,
    pub recent_inbox: Vec<NoteSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoveNoteResult {
    pub old_path: String,
    pub new_path: String,
    pub updated_notes: Vec<String>,
    pub links_rewritten: usize,
    pub note: Note,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteNoteResult {
    pub path: String,
    pub trashed_to: Option<String>,
    pub permanent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultStats {
    pub vault_path: String,
    pub note_count: usize,
    pub tag_count: usize,
    pub link_count: usize,
    pub unresolved_link_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEntry {
    pub id: i64,
    pub timestamp: i64,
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
