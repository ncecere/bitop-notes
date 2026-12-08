use thiserror::Error;

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("note not found: {0}")]
    NotFound(String),

    #[error("note already exists: {0}")]
    AlreadyExists(String),

    #[error("invalid note path '{0}': {1}")]
    InvalidPath(String, String),

    #[error("revision conflict for '{path}': expected {expected}, actual {actual}")]
    RevisionConflict {
        path: String,
        expected: String,
        actual: String,
    },

    #[error("section heading not found in '{path}': '{heading}'{available_hint}")]
    SectionNotFound {
        path: String,
        heading: String,
        available: Vec<String>,
        available_hint: String,
    },

    #[error("ambiguous section heading in '{path}': '{heading}' matches {count} headings ({candidates_hint})")]
    AmbiguousHeading {
        path: String,
        heading: String,
        count: usize,
        candidates: Vec<String>,
        candidates_hint: String,
    },

    #[error("text replacement mismatch in '{path}': expected {expected} occurrence(s), found {found}")]
    TextReplaceMismatch {
        path: String,
        expected: usize,
        found: usize,
    },

    #[error("invalid frontmatter: {0}")]
    InvalidFrontmatter(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("yaml error: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("watcher error: {0}")]
    Watcher(#[from] notify::Error),
}

pub type VaultResult<T> = Result<T, VaultError>;
