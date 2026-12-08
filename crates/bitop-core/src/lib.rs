pub mod config;
pub mod error;
pub mod index;
pub mod model;
pub mod parser;
pub mod vault;

pub use config::{ParaCategory, ParaConfig, VaultConfig};
pub use error::{VaultError, VaultResult};
pub use model::{
    ActivityEntry, ActivityFilter, Backlink, DeleteNoteResult, EditSectionOptions, FolderSummary,
    GraphEdge, GraphNeighbors, GraphNode, Heading, ListNotesFilter, MoveNoteResult, Note, NoteLink,
    NoteSummary, ParaBucketSummary, ParaOverview, PurgeTrashResult, RenameHeadingResult,
    ReplaceTextResult, SearchHit, SectionEditMode, TagCount, TrashItem, VaultEvent, VaultGraph,
    VaultGraphNode, VaultStats,
};
pub use vault::{Vault, compute_revision, normalize_note_path};
