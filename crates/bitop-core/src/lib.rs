pub mod config;
pub mod error;
pub mod index;
pub mod model;
pub mod parser;
pub mod vault;

pub use config::{ParaCategory, ParaConfig, VaultConfig};
pub use error::{VaultError, VaultResult};
pub use model::*;
pub use vault::{Vault, compute_revision, normalize_note_path};
