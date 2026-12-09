use std::fs;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::VaultResult;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ParaCategory {
    Inbox,
    Projects,
    Areas,
    Resources,
    Archive,
    Daily,
    People,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ParaConfig {
    /// Enable PARA folder conventions, auto-scaffolding, and agent instructions.
    pub enabled: bool,
    pub inbox: String,
    pub projects: String,
    pub areas: String,
    pub resources: String,
    pub archive: String,
    pub daily: String,
    pub people: String,
}

impl Default for ParaConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            inbox: "00-inbox".to_string(),
            projects: "10-projects".to_string(),
            areas: "20-areas".to_string(),
            resources: "30-resources".to_string(),
            archive: "40-archive".to_string(),
            daily: "daily".to_string(),
            people: "people".to_string(),
        }
    }
}

impl ParaConfig {
    pub fn folder_for(&self, category: ParaCategory) -> &str {
        match category {
            ParaCategory::Inbox => self.inbox.trim_matches('/'),
            ParaCategory::Projects => self.projects.trim_matches('/'),
            ParaCategory::Areas => self.areas.trim_matches('/'),
            ParaCategory::Resources => self.resources.trim_matches('/'),
            ParaCategory::Archive => self.archive.trim_matches('/'),
            ParaCategory::Daily => self.daily.trim_matches('/'),
            ParaCategory::People => self.people.trim_matches('/'),
        }
    }

    pub fn classify_path(&self, path: &str) -> Option<ParaCategory> {
        if !self.enabled {
            return None;
        }
        let checks = [
            (ParaCategory::Inbox, self.folder_for(ParaCategory::Inbox)),
            (ParaCategory::Projects, self.folder_for(ParaCategory::Projects)),
            (ParaCategory::Areas, self.folder_for(ParaCategory::Areas)),
            (ParaCategory::Resources, self.folder_for(ParaCategory::Resources)),
            (ParaCategory::Archive, self.folder_for(ParaCategory::Archive)),
            (ParaCategory::Daily, self.folder_for(ParaCategory::Daily)),
            (ParaCategory::People, self.folder_for(ParaCategory::People)),
        ];
        for (cat, folder) in checks {
            if !folder.is_empty() && path.starts_with(&format!("{folder}/")) {
                return Some(cat);
            }
        }
        None
    }

    pub fn all_folders(&self) -> Vec<(ParaCategory, &str)> {
        vec![
            (ParaCategory::Inbox, self.folder_for(ParaCategory::Inbox)),
            (ParaCategory::Projects, self.folder_for(ParaCategory::Projects)),
            (ParaCategory::Areas, self.folder_for(ParaCategory::Areas)),
            (ParaCategory::Resources, self.folder_for(ParaCategory::Resources)),
            (ParaCategory::Archive, self.folder_for(ParaCategory::Archive)),
            (ParaCategory::Daily, self.folder_for(ParaCategory::Daily)),
            (ParaCategory::People, self.folder_for(ParaCategory::People)),
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultConfig {
    pub name: String,
    pub para: ParaConfig,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            name: "bitop-notes".to_string(),
            para: ParaConfig::default(),
        }
    }
}

impl VaultConfig {
    /// Load `.bitop/config.toml` if present, otherwise write a default config file.
    pub fn load_or_create(config_path: &Path) -> VaultResult<Self> {
        if config_path.is_file() {
            let raw = fs::read_to_string(config_path)?;
            let parsed: Self = toml::from_str(&raw)
                .map_err(|e| crate::error::VaultError::InvalidArgument(format!("invalid config.toml: {e}")))?;
            return Ok(parsed);
        }

        let cfg = Self::default();
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = toml::to_string_pretty(&cfg)
            .map_err(|e| crate::error::VaultError::InvalidArgument(e.to_string()))?;
        fs::write(config_path, serialized)?;
        Ok(cfg)
    }

    /// Generate concise Markdown instructions explaining this vault's organization for MCP agents.
    pub fn agent_instructions(&self) -> String {
        if !self.para.enabled {
            return format!(
                "You are connected to the '{}' Markdown vault. Use search_notes and list_notes to explore before creating notes, and pass expected_revision when updating existing notes.",
                self.name
            );
        }
        format!(
            "You are connected to the '{}' Markdown vault organized using the PARA method:\n\
             - `{}/`: Quick captures, unsorted ideas, and agent findings awaiting triage (use `capture_inbox`).\n\
             - `{}/`: Active, goal-driven projects with a concrete outcome or deadline.\n\
             - `{}/`: Ongoing areas of responsibility (e.g. homelab, health, engineering, finances).\n\
             - `{}/`: Reference material, research, how-tos, and topic notes.\n\
             - `{}/`: Completed projects and inactive items (use `archive_note` to preserve links and metadata).\n\
             - `{}/`: Daily journal notes (use `daily_note`).\n\
             - `{}/`: People profiles, teammates, contacts, and 1:1 notes (link with `[[Name]]` from meetings and daily notes).\n\n\
             Conventions:\n\
             - Avoid creating loose files in the vault root; place notes in the appropriate PARA folder or `{}/` when unsure.\n\
             - Use `[[wikilinks]]` to connect related notes and prefer `edit_section` over full-file overwrites.\n\
             - Always pass `expected_revision` from `read_note` when editing existing notes to prevent conflicts.",
            self.name,
            self.para.inbox,
            self.para.projects,
            self.para.areas,
            self.para.resources,
            self.para.archive,
            self.para.daily,
            self.para.people,
            self.para.inbox,
        )
    }
}
