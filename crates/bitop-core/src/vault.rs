use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{NaiveDate, Utc};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tokio::sync::broadcast;
use tracing::{debug, info, warn};
use walkdir::WalkDir;

use crate::config::{ParaCategory, VaultConfig};
use crate::error::{VaultError, VaultResult};
use crate::index::{IndexedNoteInput, VaultIndex};
use crate::model::{
    ActivityEntry, Backlink, DeleteNoteResult, GraphNeighbors, ListNotesFilter, MoveNoteResult,
    Note, NoteSummary, ParaBucketSummary, ParaOverview, SearchHit, SectionEditMode, TagCount,
    VaultEvent, VaultStats,
};
use crate::parser::{
    edit_section as edit_markdown_section, parse_frontmatter, parse_markdown, render_document,
    rewrite_wikilinks,
};

const INTERNAL_DIR: &str = ".bitop";

pub struct Vault {
    root: PathBuf,
    config: VaultConfig,
    index: VaultIndex,
    events: broadcast::Sender<VaultEvent>,
}

impl Vault {
    /// Open (or initialize) a Markdown vault at `root` and synchronize its SQLite index.
    pub fn open(root: impl AsRef<Path>) -> VaultResult<Arc<Self>> {
        let root_path = root.as_ref();
        fs::create_dir_all(root_path)?;
        let canonical_root = fs::canonicalize(root_path)?;

        let config_path = canonical_root.join(INTERNAL_DIR).join("config.toml");
        let config = VaultConfig::load_or_create(&config_path)?;
        if config.para.enabled {
            for (_, folder) in config.para.all_folders() {
                if !folder.is_empty() {
                    fs::create_dir_all(canonical_root.join(folder))?;
                }
            }
        }

        let db_path = canonical_root.join(INTERNAL_DIR).join("index.db");
        let index = VaultIndex::open(&db_path)?;
        let (events, _) = broadcast::channel(256);

        let vault = Arc::new(Self {
            root: canonical_root,
            config,
            index,
            events,
        });

        let count = vault.reindex()?;
        info!(
            vault = %vault.root.display(),
            note_count = count,
            para_enabled = vault.config.para.enabled,
            "vault initialized"
        );
        Ok(vault)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config(&self) -> &VaultConfig {
        &self.config
    }

    pub fn subscribe(&self) -> broadcast::Receiver<VaultEvent> {
        self.events.subscribe()
    }

    /// Start a background filesystem watcher so external `.md` changes update the SQLite index live.
    pub fn start_watcher(self: &Arc<Self>) -> VaultResult<RecommendedWatcher> {
        let vault = Arc::clone(self);
        let root = self.root.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            match res {
                Ok(event) => {
                    if !matches!(
                        event.kind,
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                    ) {
                        return;
                    }
                    for abs_path in event.paths {
                        if let Some(rel) = vault.abs_to_note_rel(&abs_path) {
                            if abs_path.is_file() {
                                if let Err(err) = vault.index_file_from_disk(&rel) {
                                    warn!(path = %rel, error = %err, "failed to reindex modified note");
                                }
                            } else if !abs_path.exists() {
                                if let Err(err) = vault.index.remove_note(&rel) {
                                    warn!(path = %rel, error = %err, "failed to remove deleted note from index");
                                } else {
                                    let _ = vault.events.send(VaultEvent::NoteDeleted { path: rel });
                                }
                            }
                        }
                    }
                }
                Err(err) => warn!(error = %err, "filesystem watcher error"),
            }
        })?;

        watcher.watch(&root, RecursiveMode::Recursive)?;
        info!(vault = %root.display(), "vault filesystem watcher started");
        Ok(watcher)
    }

    /// Reconcile all `.md` files on disk with the SQLite index.
    pub fn reindex(&self) -> VaultResult<usize> {
        let existing = self.index.existing_revisions()?;
        let mut seen = HashSet::new();

        struct OwnedEntry {
            path: String,
            revision: String,
            modified_at: i64,
            size_bytes: u64,
            parsed: crate::parser::ParsedNote,
        }

        let mut to_upsert: Vec<OwnedEntry> = Vec::new();
        let mut total_count = 0usize;

        for entry in WalkDir::new(&self.root)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                let name = e.file_name().to_string_lossy();
                !name.starts_with('.')
            })
        {
            let entry = match entry {
                Ok(e) => e,
                Err(err) => {
                    warn!(error = %err, "skipping unreadable vault entry");
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let Some(rel) = self.abs_to_note_rel(entry.path()) else {
                continue;
            };
            total_count += 1;
            seen.insert(rel.clone());

            let bytes = fs::read(entry.path())?;
            let revision = compute_revision(&bytes);
            if existing.get(&rel).map(|r| r == &revision).unwrap_or(false) {
                continue;
            }

            let raw = String::from_utf8_lossy(&bytes);
            let parsed = parse_markdown(&rel, &raw);
            let (modified_at, size_bytes) = file_metadata_info(entry.path(), bytes.len() as u64);

            to_upsert.push(OwnedEntry {
                path: rel,
                revision,
                modified_at,
                size_bytes,
                parsed,
            });
        }

        let removed: Vec<String> = existing
            .keys()
            .filter(|k| !seen.contains(*k))
            .cloned()
            .collect();

        if !to_upsert.is_empty() || !removed.is_empty() {
            let inputs: Vec<IndexedNoteInput<'_>> = to_upsert
                .iter()
                .map(|e| IndexedNoteInput {
                    path: &e.path,
                    revision: &e.revision,
                    modified_at: e.modified_at,
                    size_bytes: e.size_bytes,
                    parsed: &e.parsed,
                })
                .collect();
            self.index.upsert_batch(&inputs, &removed)?;
            debug!(
                upserted = inputs.len(),
                removed = removed.len(),
                "vault index reconciled"
            );
        }

        let _ = self.events.send(VaultEvent::Reindexed {
            note_count: total_count,
        });
        Ok(total_count)
    }

    pub fn list_notes(&self, filter: &ListNotesFilter) -> VaultResult<Vec<NoteSummary>> {
        let mut resolved = filter.clone();
        if resolved.folder.is_none()
            && let Some(cat) = resolved.category
        {
            resolved.folder = Some(self.config.para.folder_for(cat).to_string());
        }
        self.index.list_notes(&resolved)
    }

    pub fn para_overview(&self) -> VaultResult<ParaOverview> {
        let mut buckets = Vec::new();
        for (category, folder) in self.config.para.all_folders() {
            let notes = self.index.list_notes(&ListNotesFilter {
                folder: Some(folder.to_string()),
                limit: Some(1000),
                ..Default::default()
            })?;
            buckets.push(ParaBucketSummary {
                category,
                folder: folder.to_string(),
                note_count: notes.len(),
            });
        }
        let recent_inbox = self.index.list_notes(&ListNotesFilter {
            folder: Some(self.config.para.folder_for(ParaCategory::Inbox).to_string()),
            limit: Some(10),
            ..Default::default()
        })?;
        Ok(ParaOverview {
            enabled: self.config.para.enabled,
            buckets,
            recent_inbox,
        })
    }

    /// Capture a quick note into the configured PARA Inbox folder.
    pub fn capture_inbox(
        &self,
        title: &str,
        content: &str,
        tags: &[String],
        source: Option<&str>,
    ) -> VaultResult<Note> {
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err(VaultError::InvalidArgument("title cannot be empty".into()));
        }

        let slug = slugify(clean_title);
        let date_prefix = Utc::now().format("%Y-%m-%d");
        let inbox_dir = self.config.para.folder_for(ParaCategory::Inbox);

        let mut candidate = if inbox_dir.is_empty() {
            format!("{date_prefix}-{slug}.md")
        } else {
            format!("{inbox_dir}/{date_prefix}-{slug}.md")
        };

        let mut counter = 2usize;
        while self.abs_path(&candidate).exists() {
            candidate = if inbox_dir.is_empty() {
                format!("{date_prefix}-{slug}-{counter}.md")
            } else {
                format!("{inbox_dir}/{date_prefix}-{slug}-{counter}.md")
            };
            counter += 1;
        }

        let mut fm = Map::new();
        fm.insert("title".into(), Value::String(clean_title.to_string()));
        fm.insert(
            "created_at".into(),
            Value::String(Utc::now().to_rfc3339()),
        );
        fm.insert("status".into(), Value::String("inbox".into()));
        if let Some(src) = source
            && !src.trim().is_empty()
        {
            fm.insert("source".into(), Value::String(src.trim().to_string()));
        }
        let mut merged_tags: Vec<Value> = vec![Value::String("inbox".into())];
        for t in tags {
            let norm = crate::parser::normalize_tag(t);
            if !norm.is_empty() && norm != "inbox" {
                merged_tags.push(Value::String(norm));
            }
        }
        fm.insert("tags".into(), Value::Array(merged_tags));

        let body = if content.trim_start().starts_with("# ") {
            format!("\n{content}\n")
        } else {
            format!("\n# {clean_title}\n\n{}\n", content.trim_matches('\n'))
        };

        let rendered = render_document(&fm, &body)?;
        self.write_and_index(&candidate, &rendered)?;
        self.read_note(&candidate)
    }

    /// Move a note into the configured PARA Archive folder, stamp frontmatter, and rewrite links.
    pub fn archive_note(&self, raw_path: &str, rewrite_links: bool) -> VaultResult<MoveNoteResult> {
        let old_rel = normalize_note_path(raw_path)?;
        let archive_dir = self.config.para.folder_for(ParaCategory::Archive);
        if archive_dir.is_empty() {
            return Err(VaultError::InvalidArgument(
                "archive folder is not configured".into(),
            ));
        }
        if old_rel.starts_with(&format!("{archive_dir}/")) {
            let note = self.read_note(&old_rel)?;
            return Ok(MoveNoteResult {
                old_path: old_rel.clone(),
                new_path: old_rel,
                updated_notes: Vec::new(),
                links_rewritten: 0,
                note,
            });
        }

        // Strip leading PARA source folder if present (e.g. `10-projects/foo/bar.md` -> `40-archive/foo/bar.md`),
        // or preserve full subpath if outside PARA folders.
        let relative_inner = [
            self.config.para.folder_for(ParaCategory::Inbox),
            self.config.para.folder_for(ParaCategory::Projects),
            self.config.para.folder_for(ParaCategory::Areas),
            self.config.para.folder_for(ParaCategory::Resources),
        ]
        .iter()
        .find_map(|prefix| {
            if !prefix.is_empty() {
                old_rel.strip_prefix(&format!("{prefix}/"))
            } else {
                None
            }
        })
        .unwrap_or(&old_rel);

        let mut target_rel = format!("{archive_dir}/{relative_inner}");
        if self.abs_path(&target_rel).exists() {
            let date_suffix = Utc::now().format("%Y%m%d");
            let stem = crate::parser::strip_md_ext(&target_rel);
            target_rel = format!("{stem}-{date_suffix}.md");
        }

        // Stamp archive metadata before moving so the archived file always records status/date.
        let mut set = Map::new();
        set.insert("status".into(), Value::String("archived".into()));
        set.insert(
            "archived_at".into(),
            Value::String(Utc::now().format("%Y-%m-%d").to_string()),
        );
        self.update_frontmatter(&old_rel, &set, &[], None)?;

        self.move_note(&old_rel, &target_rel, rewrite_links)
    }

    pub fn search_notes(
        &self,
        query: &str,
        folder: Option<&str>,
        tag: Option<&str>,
        limit: usize,
    ) -> VaultResult<Vec<SearchHit>> {
        self.index.search_notes(query, folder, tag, limit)
    }

    pub fn list_tags(&self) -> VaultResult<Vec<TagCount>> {
        self.index.list_tags()
    }

    pub fn stats(&self) -> VaultResult<VaultStats> {
        self.index.stats(&self.root.display().to_string())
    }

    pub fn record_activity(
        &self,
        actor: &str,
        action: &str,
        path: Option<&str>,
        summary: &str,
    ) -> VaultResult<ActivityEntry> {
        let ts = Utc::now().timestamp();
        let entry = self.index.record_activity(ts, actor, action, path, summary)?;
        let _ = self.events.send(VaultEvent::ActivityLogged {
            entry: entry.clone(),
        });
        Ok(entry)
    }

    pub fn list_activity(&self, limit: usize) -> VaultResult<Vec<ActivityEntry>> {
        self.index.list_activity(limit)
    }

    pub fn get_backlinks(&self, raw_path: &str) -> VaultResult<Vec<Backlink>> {
        let rel = normalize_note_path(raw_path)?;
        if !self.abs_path(&rel).is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.index.get_backlinks(&rel)
    }

    pub fn get_graph_neighbors(&self, raw_path: &str, depth: usize) -> VaultResult<GraphNeighbors> {
        let rel = normalize_note_path(raw_path)?;
        if !self.abs_path(&rel).is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.index.get_graph_neighbors(&rel, depth)
    }

    pub fn read_note(&self, raw_path: &str) -> VaultResult<Note> {
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }

        let bytes = fs::read(&abs)?;
        let revision = compute_revision(&bytes);
        let content = String::from_utf8_lossy(&bytes).into_owned();
        let parsed = parse_markdown(&rel, &content);
        let (modified_at, size_bytes) = file_metadata_info(&abs, bytes.len() as u64);

        if !self.index.note_exists(&rel)? {
            self.index.upsert_note(&IndexedNoteInput {
                path: &rel,
                revision: &revision,
                modified_at,
                size_bytes,
                parsed: &parsed,
            })?;
        }

        let outgoing_links = self.index.get_outgoing_links(&rel)?;
        let backlinks = self.index.get_backlinks(&rel)?;

        Ok(Note {
            path: rel,
            title: parsed.title,
            revision,
            content,
            body: parsed.body,
            frontmatter: parsed.frontmatter,
            tags: parsed.tags,
            headings: parsed.headings,
            outgoing_links,
            backlinks,
            modified_at,
            size_bytes,
        })
    }

    pub fn create_note(
        &self,
        raw_path: &str,
        content: &str,
        frontmatter: Option<&Map<String, Value>>,
        overwrite: bool,
    ) -> VaultResult<Note> {
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if abs.exists() && !overwrite {
            return Err(VaultError::AlreadyExists(rel));
        }

        let final_content = match frontmatter {
            Some(fm) if !fm.is_empty() => {
                let (mut existing_fm, body) = parse_frontmatter(content)?;
                for (k, v) in fm {
                    existing_fm.insert(k.clone(), v.clone());
                }
                render_document(&existing_fm, body)?
            }
            _ => content.to_string(),
        };

        self.write_and_index(&rel, &final_content)?;
        self.read_note(&rel)
    }

    pub fn update_note(
        &self,
        raw_path: &str,
        content: &str,
        expected_revision: Option<&str>,
    ) -> VaultResult<Note> {
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.verify_revision(&rel, &abs, expected_revision)?;
        self.write_and_index(&rel, content)?;
        self.read_note(&rel)
    }

    pub fn append_to_note(
        &self,
        raw_path: &str,
        text: &str,
        expected_revision: Option<&str>,
        create_if_missing: bool,
    ) -> VaultResult<Note> {
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            if !create_if_missing {
                return Err(VaultError::NotFound(rel));
            }
            let mut initial = text.to_string();
            if !initial.ends_with('\n') {
                initial.push('\n');
            }
            self.write_and_index(&rel, &initial)?;
            return self.read_note(&rel);
        }

        self.verify_revision(&rel, &abs, expected_revision)?;
        let mut existing = fs::read_to_string(&abs)?;
        if !existing.is_empty() && !existing.ends_with('\n') {
            existing.push('\n');
        }
        existing.push_str(text);
        if !existing.ends_with('\n') {
            existing.push('\n');
        }
        self.write_and_index(&rel, &existing)?;
        self.read_note(&rel)
    }

    pub fn edit_section(
        &self,
        raw_path: &str,
        heading: &str,
        new_content: &str,
        mode: SectionEditMode,
        create_if_missing: bool,
        expected_revision: Option<&str>,
    ) -> VaultResult<Note> {
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.verify_revision(&rel, &abs, expected_revision)?;
        let existing = fs::read_to_string(&abs)?;
        let updated =
            edit_markdown_section(&rel, &existing, heading, new_content, mode, create_if_missing)?;
        self.write_and_index(&rel, &updated)?;
        self.read_note(&rel)
    }

    pub fn update_frontmatter(
        &self,
        raw_path: &str,
        set: &Map<String, Value>,
        remove: &[String],
        expected_revision: Option<&str>,
    ) -> VaultResult<Note> {
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.verify_revision(&rel, &abs, expected_revision)?;
        let existing = fs::read_to_string(&abs)?;
        let (mut fm, body) = parse_frontmatter(&existing)?;

        for key in remove {
            fm.remove(key);
        }
        for (k, v) in set {
            fm.insert(k.clone(), v.clone());
        }

        let updated = render_document(&fm, body)?;
        self.write_and_index(&rel, &updated)?;
        self.read_note(&rel)
    }

    pub fn move_note(
        &self,
        old_raw_path: &str,
        new_raw_path: &str,
        rewrite_links: bool,
    ) -> VaultResult<MoveNoteResult> {
        let old_rel = normalize_note_path(old_raw_path)?;
        let new_rel = normalize_note_path(new_raw_path)?;
        if old_rel == new_rel {
            let note = self.read_note(&old_rel)?;
            return Ok(MoveNoteResult {
                old_path: old_rel,
                new_path: new_rel,
                updated_notes: Vec::new(),
                links_rewritten: 0,
                note,
            });
        }

        let old_abs = self.abs_path(&old_rel);
        let new_abs = self.abs_path(&new_rel);
        if !old_abs.is_file() {
            return Err(VaultError::NotFound(old_rel));
        }
        if new_abs.exists() {
            return Err(VaultError::AlreadyExists(new_rel));
        }

        let backlinks = if rewrite_links {
            self.index.get_backlinks(&old_rel)?
        } else {
            Vec::new()
        };

        if let Some(parent) = new_abs.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&old_abs, &new_abs)?;
        self.index.remove_note(&old_rel)?;
        self.index_file_from_disk(&new_rel)?;

        let mut updated_notes = Vec::new();
        let mut links_rewritten = 0usize;

        if rewrite_links {
            let mut seen_sources = HashSet::new();
            for bl in backlinks {
                let source = if bl.source_path == old_rel {
                    new_rel.clone()
                } else {
                    bl.source_path
                };
                if !seen_sources.insert(source.clone()) {
                    continue;
                }
                let src_abs = self.abs_path(&source);
                if !src_abs.is_file() {
                    continue;
                }
                let raw = fs::read_to_string(&src_abs)?;
                let (rewritten, count) = rewrite_wikilinks(&raw, &old_rel, &new_rel);
                if count > 0 {
                    self.write_and_index(&source, &rewritten)?;
                    links_rewritten += count;
                    updated_notes.push(source);
                }
            }
        }

        let _ = self.events.send(VaultEvent::NoteMoved {
            old_path: old_rel.clone(),
            new_path: new_rel.clone(),
        });

        let note = self.read_note(&new_rel)?;
        Ok(MoveNoteResult {
            old_path: old_rel,
            new_path: new_rel,
            updated_notes,
            links_rewritten,
            note,
        })
    }

    pub fn delete_note(&self, raw_path: &str, permanent: bool) -> VaultResult<DeleteNoteResult> {
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }

        let trashed_to = if permanent {
            fs::remove_file(&abs)?;
            None
        } else {
            let ts = Utc::now().format("%Y%m%dT%H%M%SZ");
            let trash_rel = format!("{INTERNAL_DIR}/trash/{ts}/{rel}");
            let trash_abs = self.root.join(&trash_rel);
            if let Some(parent) = trash_abs.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(&abs, &trash_abs)?;
            Some(trash_rel)
        };

        self.index.remove_note(&rel)?;
        let _ = self.events.send(VaultEvent::NoteDeleted { path: rel.clone() });

        Ok(DeleteNoteResult {
            path: rel,
            trashed_to,
            permanent,
        })
    }

    pub fn daily_note(
        &self,
        date: Option<&str>,
        folder: Option<&str>,
        append: Option<&str>,
    ) -> VaultResult<Note> {
        let resolved_date = match date {
            Some(d) => {
                NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").map_err(|e| {
                    VaultError::InvalidArgument(format!("date must be YYYY-MM-DD: {e}"))
                })?
            }
            None => Utc::now().date_naive(),
        };
        let date_str = resolved_date.format("%Y-%m-%d").to_string();
        let default_daily = self.config.para.folder_for(ParaCategory::Daily);
        let dir = folder
            .unwrap_or(if default_daily.is_empty() {
                "daily"
            } else {
                default_daily
            })
            .trim()
            .trim_matches('/');
        let rel = if dir.is_empty() {
            format!("{date_str}.md")
        } else {
            format!("{dir}/{date_str}.md")
        };

        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            let initial = format!(
                "---\ndate: {date_str}\ntags:\n  - daily\n---\n\n# {date_str}\n\n## Notes\n\n"
            );
            self.write_and_index(&rel, &initial)?;
        }

        if let Some(text) = append
            && !text.trim().is_empty()
        {
            return self.append_to_note(&rel, text, None, false);
        }

        self.read_note(&rel)
    }

    fn verify_revision(
        &self,
        rel: &str,
        abs: &Path,
        expected: Option<&str>,
    ) -> VaultResult<()> {
        let Some(expected_rev) = expected else {
            return Ok(());
        };
        let bytes = fs::read(abs)?;
        let actual = compute_revision(&bytes);
        if actual != expected_rev {
            return Err(VaultError::RevisionConflict {
                path: rel.to_string(),
                expected: expected_rev.to_string(),
                actual,
            });
        }
        Ok(())
    }

    fn write_and_index(&self, rel: &str, content: &str) -> VaultResult<String> {
        let abs = self.abs_path(rel);
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent)?;
        }

        // Atomic write via sibling temporary file + rename.
        let tmp_name = format!(
            ".bitop-tmp-{}-{}.md",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let tmp_path = abs
            .parent()
            .unwrap_or(&self.root)
            .join(tmp_name);

        fs::write(&tmp_path, content.as_bytes())?;
        fs::rename(&tmp_path, &abs)?;

        let revision = compute_revision(content.as_bytes());
        let parsed = parse_markdown(rel, content);
        let (modified_at, size_bytes) = file_metadata_info(&abs, content.len() as u64);

        self.index.upsert_note(&IndexedNoteInput {
            path: rel,
            revision: &revision,
            modified_at,
            size_bytes,
            parsed: &parsed,
        })?;

        let _ = self.events.send(VaultEvent::NoteUpserted {
            path: rel.to_string(),
            revision: revision.clone(),
        });

        Ok(revision)
    }

    fn index_file_from_disk(&self, rel: &str) -> VaultResult<()> {
        let abs = self.abs_path(rel);
        if !abs.is_file() {
            return Ok(());
        }
        let bytes = fs::read(&abs)?;
        let revision = compute_revision(&bytes);
        let content = String::from_utf8_lossy(&bytes);
        let parsed = parse_markdown(rel, &content);
        let (modified_at, size_bytes) = file_metadata_info(&abs, bytes.len() as u64);

        self.index.upsert_note(&IndexedNoteInput {
            path: rel,
            revision: &revision,
            modified_at,
            size_bytes,
            parsed: &parsed,
        })?;

        let _ = self.events.send(VaultEvent::NoteUpserted {
            path: rel.to_string(),
            revision,
        });
        Ok(())
    }

    fn abs_path(&self, normalized_rel: &str) -> PathBuf {
        self.root.join(normalized_rel)
    }

    fn abs_to_note_rel(&self, abs: &Path) -> Option<String> {
        let rel = abs.strip_prefix(&self.root).ok()?;
        let ext = rel.extension()?.to_str()?;
        if !ext.eq_ignore_ascii_case("md") {
            return None;
        }
        let mut parts = Vec::new();
        for comp in rel.components() {
            match comp {
                Component::Normal(seg) => {
                    let s = seg.to_str()?;
                    if s.starts_with('.') {
                        return None;
                    }
                    parts.push(s);
                }
                _ => return None,
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("/"))
        }
    }
}

/// Validate and normalize a vault-relative Markdown note path (always POSIX `/` and `.md`).
pub fn normalize_note_path(raw: &str) -> VaultResult<String> {
    let trimmed = raw.trim().replace('\\', "/");
    let trimmed = trimmed.trim_start_matches('/');
    if trimmed.is_empty() {
        return Err(VaultError::InvalidPath(
            raw.to_string(),
            "path cannot be empty".into(),
        ));
    }

    let mut segments = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(VaultError::InvalidPath(
                raw.to_string(),
                "path traversal ('..') is not allowed".into(),
            ));
        }
        if seg.starts_with('.') {
            return Err(VaultError::InvalidPath(
                raw.to_string(),
                "hidden files and internal directories are not allowed".into(),
            ));
        }
        if seg.contains('\0') {
            return Err(VaultError::InvalidPath(
                raw.to_string(),
                "null bytes are not allowed".into(),
            ));
        }
        segments.push(seg.to_string());
    }

    if segments.is_empty() {
        return Err(VaultError::InvalidPath(
            raw.to_string(),
            "path has no valid filename".into(),
        ));
    }

    let last = segments.last_mut().expect("non-empty segments");
    if !last.to_ascii_lowercase().ends_with(".md") {
        last.push_str(".md");
    }

    Ok(segments.join("/"))
}

pub fn compute_revision(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn slugify(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "note".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn file_metadata_info(path: &Path, fallback_len: u64) -> (i64, u64) {
    match fs::metadata(path) {
        Ok(meta) => {
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            (modified, meta.len())
        }
        Err(_) => (0, fallback_len),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    #[test]
    fn path_normalization_rejects_traversal_and_hidden_dirs() {
        assert_eq!(normalize_note_path("projects/alpha").unwrap(), "projects/alpha.md");
        assert_eq!(normalize_note_path("/notes/hello.md").unwrap(), "notes/hello.md");
        assert!(normalize_note_path("../secret.md").is_err());
        assert!(normalize_note_path(".bitop/index.db").is_err());
        assert!(normalize_note_path("   ").is_err());
    }

    #[test]
    fn full_vault_lifecycle_search_links_sections_and_move() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        let n1 = vault
            .create_note(
                "projects/bitop",
                "# Bitop Notes\n\nBuilt with Rust and [[mcp-design|MCP]]. #rust #k8s\n\n## Tasks\n- Build core\n",
                None,
                false,
            )
            .unwrap();
        assert_eq!(n1.path, "projects/bitop.md");
        assert_eq!(n1.title, "Bitop Notes");

        let n2 = vault
            .create_note(
                "mcp-design",
                "# MCP Design\n\nLinked from [[bitop]]. #mcp\n",
                None,
                false,
            )
            .unwrap();
        assert_eq!(n2.backlinks.len(), 1);
        assert_eq!(n2.backlinks[0].source_path, "projects/bitop.md");

        // Full-text search
        let hits = vault.search_notes("Rust MCP", None, None, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "projects/bitop.md");

        // Revision conflict protection
        let conflict = vault.update_note("projects/bitop", "clobber", Some("bad-rev"));
        assert!(matches!(conflict, Err(VaultError::RevisionConflict { .. })));

        // Section edit
        let edited = vault
            .edit_section(
                "projects/bitop",
                "Tasks",
                "- Build MCP server",
                SectionEditMode::Append,
                false,
                Some(&n1.revision),
            )
            .unwrap();
        assert!(edited.content.contains("- Build core\n- Build MCP server"));

        // Frontmatter update
        let mut set = Map::new();
        set.insert("status".into(), json!("active"));
        let with_fm = vault
            .update_frontmatter("projects/bitop", &set, &[], Some(&edited.revision))
            .unwrap();
        assert_eq!(with_fm.frontmatter.get("status"), Some(&json!("active")));

        // Move note + rewrite incoming wikilinks
        let moved = vault
            .move_note("mcp-design", "architecture/mcp-server", true)
            .unwrap();
        assert_eq!(moved.new_path, "architecture/mcp-server.md");
        assert_eq!(moved.links_rewritten, 1);
        let refreshed_n1 = vault.read_note("projects/bitop").unwrap();
        assert!(refreshed_n1
            .content
            .contains("[[architecture/mcp-server|MCP]]"));

        // Graph neighbors
        let graph = vault.get_graph_neighbors("projects/bitop", 1).unwrap();
        assert_eq!(graph.nodes.len(), 2);

        // Daily note
        let daily = vault
            .daily_note(Some("2026-12-07"), None, Some("- Deployed to k8s"))
            .unwrap();
        assert_eq!(daily.path, "daily/2026-12-07.md");
        assert!(daily.content.contains("- Deployed to k8s"));

        // Soft delete
        let deleted = vault.delete_note("daily/2026-12-07", false).unwrap();
        assert!(deleted.trashed_to.is_some());
        assert!(matches!(
            vault.read_note("daily/2026-12-07"),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn para_capture_overview_and_archive() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        assert!(dir.path().join("00-inbox").is_dir());
        assert!(dir.path().join("10-projects").is_dir());
        assert!(dir.path().join("40-archive").is_dir());
        assert!(dir.path().join(".bitop/config.toml").is_file());

        let captured = vault
            .capture_inbox(
                "Cluster Ingress Ideas",
                "Evaluate Gateway API vs NGINX.",
                &["k8s".into(), "networking".into()],
                Some("agent"),
            )
            .unwrap();
        assert!(captured.path.starts_with("00-inbox/"));
        assert!(captured.tags.contains(&"inbox".to_string()));
        assert!(captured.tags.contains(&"k8s".to_string()));

        vault
            .create_note(
                "10-projects/homelab-upgrade",
                "# Homelab Upgrade\n\nUpgrade k8s nodes.",
                None,
                false,
            )
            .unwrap();
        vault
            .create_note(
                "20-areas/homelab",
                "# Homelab\n\nActive project: [[homelab-upgrade]].",
                None,
                false,
            )
            .unwrap();

        let overview = vault.para_overview().unwrap();
        assert!(overview.enabled);
        assert_eq!(overview.recent_inbox.len(), 1);

        let projects = vault
            .list_notes(&ListNotesFilter {
                category: Some(ParaCategory::Projects),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].path, "10-projects/homelab-upgrade.md");

        let archived = vault
            .archive_note("10-projects/homelab-upgrade", true)
            .unwrap();
        assert_eq!(archived.new_path, "40-archive/homelab-upgrade.md");
        assert_eq!(archived.links_rewritten, 1);
        assert_eq!(
            archived.note.frontmatter.get("status"),
            Some(&json!("archived"))
        );
        let area = vault.read_note("20-areas/homelab").unwrap();
        assert!(area.content.contains("[[40-archive/homelab-upgrade]]"));
    }
}
