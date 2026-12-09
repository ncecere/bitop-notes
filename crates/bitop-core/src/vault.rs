use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Local, NaiveDate, Utc};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use rand::RngExt;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tokio::sync::broadcast;
use tracing::{debug, info, warn};
use walkdir::WalkDir;

use crate::config::{ParaCategory, VaultConfig};
use crate::error::{VaultError, VaultResult};
use crate::index::{IndexedNoteInput, VaultIndex};
use crate::model::{
    ActivityEntry, ActivityFilter, Backlink, DeleteNoteResult, EditSectionOptions, FolderSummary,
    GraphNeighbors, ListNotesFilter, MoveNoteResult, Note, NoteSummary, ParaBucketSummary,
    ParaOverview, PurgeTrashResult, RenameHeadingResult, ReplaceTextResult, SearchHit,
    SectionEditMode, TagCount, TrashItem, VaultEvent, VaultGraph, VaultStats, unix_to_iso,
};
use crate::parser::{
    build_canonical_target_map, build_exact_path_map, edit_section_with_options,
    find_prose_mention, parse_frontmatter, parse_markdown, rename_heading_in_markdown,
    render_document, rewrite_heading_links_canonical, rewrite_links_for_move,
    rewrite_outgoing_relative_md_links_for_move, validate_frontmatter,
};

const INTERNAL_DIR: &str = ".bitop";

pub struct Vault {
    root: PathBuf,
    config: VaultConfig,
    index: VaultIndex,
    write_lock: Mutex<()>,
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
            write_lock: Mutex::new(()),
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
    /// Acquires `write_lock` so watcher updates never race in-process multi-step mutations.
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
                    let _guard = vault.write_lock.lock().expect("write lock poisoned");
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
        let _guard = self.write_lock.lock().expect("write lock poisoned");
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

    pub fn list_notes_paged(
        &self,
        filter: &ListNotesFilter,
    ) -> VaultResult<(Vec<NoteSummary>, usize)> {
        let mut resolved = filter.clone();
        if resolved.folder.is_none()
            && let Some(cat) = resolved.category
        {
            resolved.folder = Some(self.config.para.folder_for(cat).to_string());
        }
        self.index.list_notes_paged(&resolved)
    }

    /// List all notes in the vault without the 1,000-row API pagination cap (for web explorer & folder counts).
    pub fn list_all_notes_unbounded(&self) -> VaultResult<Vec<NoteSummary>> {
        self.index.list_all_notes_unbounded()
    }

    /// List all folders in the vault (including configured PARA buckets and nested subdirectories) with note counts.
    pub fn list_folders(&self) -> VaultResult<Vec<FolderSummary>> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let para_folders = self.config.para.all_folders();

        if self.config.para.enabled {
            for (_, folder) in &para_folders {
                if !folder.is_empty() {
                    counts.entry(folder.to_string()).or_insert(0);
                }
            }
        }

        for entry in WalkDir::new(&self.root)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                let name = e.file_name().to_string_lossy();
                !name.starts_with('.') && name != "attachments"
            })
            .flatten()
        {
            if entry.depth() == 0 || !entry.file_type().is_dir() {
                continue;
            }
            if let Ok(rel) = entry.path().strip_prefix(&self.root) {
                let rel_str = rel
                    .components()
                    .filter_map(|c| match c {
                        Component::Normal(s) => s.to_str(),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                if !rel_str.is_empty() {
                    counts.entry(rel_str).or_insert(0);
                }
            }
        }

        let notes = self.index.list_all_notes_unbounded()?;
        for n in &notes {
            let mut parent = Path::new(&n.path).parent();
            while let Some(p) = parent {
                let s = p.to_string_lossy();
                if s.is_empty() {
                    break;
                }
                *counts.entry(s.to_string()).or_insert(0) += 1;
                parent = p.parent();
            }
        }

        let mut out = Vec::with_capacity(counts.len());
        for (folder, note_count) in counts {
            let para_category = para_folders
                .iter()
                .find(|(_, f)| *f == folder)
                .map(|(cat, _)| *cat);
            out.push(FolderSummary {
                folder,
                note_count,
                para_category,
            });
        }
        Ok(out)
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
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err(VaultError::InvalidArgument("title cannot be empty".into()));
        }

        let slug = slugify(clean_title);
        let date_prefix = Local::now().format("%Y-%m-%d");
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

    /// Move a note into the configured PARA Archive folder, stamping metadata atomically under `write_lock`.
    pub fn archive_note(&self, raw_path: &str, rewrite_links: bool) -> VaultResult<MoveNoteResult> {
        self.archive_note_checked(raw_path, rewrite_links, None)
    }

    pub fn archive_note_checked(
        &self,
        raw_path: &str,
        rewrite_links: bool,
        expected_revision: Option<&str>,
    ) -> VaultResult<MoveNoteResult> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let old_rel = normalize_note_path(raw_path)?;
        let archive_dir = self.config.para.folder_for(ParaCategory::Archive);
        if archive_dir.is_empty() {
            return Err(VaultError::InvalidArgument(
                "archive folder is not configured".into(),
            ));
        }

        let old_abs = self.abs_path(&old_rel);
        if !old_abs.is_file() {
            return Err(VaultError::NotFound(old_rel));
        }
        self.verify_revision(&old_rel, &old_abs, expected_revision)?;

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

        let relative_inner = [
            self.config.para.folder_for(ParaCategory::Inbox),
            self.config.para.folder_for(ParaCategory::Projects),
            self.config.para.folder_for(ParaCategory::Areas),
            self.config.para.folder_for(ParaCategory::Resources),
            self.config.para.folder_for(ParaCategory::People),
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
            let date_suffix = Local::now().format("%Y%m%d");
            let stem = crate::parser::strip_md_ext(&target_rel).to_string();
            let mut candidate = format!("{stem}-{date_suffix}.md");
            let mut n = 2usize;
            while self.abs_path(&candidate).exists() {
                candidate = format!("{stem}-{date_suffix}-{n}.md");
                n += 1;
            }
            target_rel = candidate;
        }

        // Prepare updated archived content BEFORE mutating disk so no partial state occurs on error.
        let existing_bytes = fs::read(&old_abs)?;
        let existing_str = String::from_utf8_lossy(&existing_bytes);
        let (mut fm, body) = parse_frontmatter(&existing_str)?;
        fm.insert("status".into(), Value::String("archived".into()));
        fm.insert(
            "archived_at".into(),
            Value::String(Local::now().format("%Y-%m-%d").to_string()),
        );
        let archived_content = render_document(&fm, body)?;

        let (pre_move_lookup, pre_move_exact_lookup) = if rewrite_links {
            let entries = self.index.all_notes_for_lookup()?;
            (
                build_canonical_target_map(&entries),
                build_exact_path_map(&entries),
            )
        } else {
            (
                std::collections::HashMap::new(),
                std::collections::HashMap::new(),
            )
        };
        let backlinks = if rewrite_links {
            self.index.get_backlinks(&old_rel)?
        } else {
            Vec::new()
        };

        let target_abs = self.abs_path(&target_rel);
        atomic_write_file(&target_abs, archived_content.as_bytes())?;
        if let Err(err) = fs::remove_file(&old_abs) {
            let _ = fs::remove_file(&target_abs);
            return Err(err.into());
        }

        if let Err(err) = self.index.remove_note(&old_rel).and_then(|()| self.index_file_from_disk(&target_rel)) {
            // Roll back disk move so disk and index stay consistent.
            let _ = atomic_write_file(&old_abs, &existing_bytes);
            let _ = fs::remove_file(&target_abs);
            let _ = self.index_file_from_disk(&old_rel);
            return Err(err);
        }

        self.cleanup_empty_non_para_parents(old_abs.parent());

        let (updated_notes, links_rewritten) = if rewrite_links {
            let post_move_lookup = build_canonical_target_map(&self.index.all_notes_for_lookup()?);
            self.rewrite_links_after_move_locked(
                &old_rel,
                &target_rel,
                &pre_move_lookup,
                &pre_move_exact_lookup,
                &post_move_lookup,
                backlinks,
            )?
        } else {
            (Vec::new(), 0)
        };

        let _ = self.events.send(VaultEvent::NoteMoved {
            old_path: old_rel.clone(),
            new_path: target_rel.clone(),
        });

        let note = self.read_note(&target_rel)?;
        Ok(MoveNoteResult {
            old_path: old_rel,
            new_path: target_rel,
            updated_notes,
            links_rewritten,
            note,
        })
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
        let safe_name = self
            .root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("vault");
        self.index.stats(safe_name)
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

    pub fn list_activity_filtered(&self, filter: &ActivityFilter) -> VaultResult<Vec<ActivityEntry>> {
        self.index.list_activity_filtered(filter)
    }

    pub fn all_note_paths_and_titles(&self) -> VaultResult<Vec<(String, String)>> {
        self.index.all_note_paths_and_titles()
    }

    pub fn all_notes_for_lookup(&self) -> VaultResult<Vec<(String, String, Vec<String>)>> {
        self.index.all_notes_for_lookup()
    }

    pub fn full_vault_graph(&self) -> VaultResult<VaultGraph> {
        self.index.full_vault_graph()
    }

    pub fn list_trash(&self) -> VaultResult<Vec<TrashItem>> {
        let trash_root = self.root.join(INTERNAL_DIR).join("trash");
        if !trash_root.is_dir() {
            return Ok(Vec::new());
        }
        let mut items = Vec::new();
        for entry in WalkDir::new(&trash_root).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel_from_trash) = entry.path().strip_prefix(&trash_root) else {
                continue;
            };
            let rel_str = rel_from_trash
                .components()
                .filter_map(|c| match c {
                    Component::Normal(s) => s.to_str(),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("/");
            let Some((ts_dir, original_path)) = rel_str.split_once('/') else {
                continue;
            };
            let size_bytes = fs::metadata(entry.path()).map(|m| m.len()).unwrap_or(0);
            items.push(TrashItem {
                trash_path: format!("{INTERNAL_DIR}/trash/{rel_str}"),
                original_path: original_path.to_string(),
                trashed_at: format_trash_dir_iso(ts_dir),
                size_bytes,
            });
        }
        items.sort_by(|a, b| b.trashed_at.cmp(&a.trashed_at));
        Ok(items)
    }

    pub fn restore_trash(&self, trash_rel: &str) -> VaultResult<Note> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let (clean, orig_part) = validate_trash_rel_path(trash_rel)?;
        let src_abs = self.root.join(&clean);
        if !src_abs.is_file() {
            return Err(VaultError::NotFound(clean));
        }

        let base_dest = normalize_note_path(&orig_part)?;
        let mut dest_rel = base_dest.clone();
        if self.abs_path(&dest_rel).exists() {
            let stem = crate::parser::strip_md_ext(&base_dest);
            loop {
                let ts = Utc::now().format("%Y%m%d-%H%M%S");
                let rand_hex = random_hex_suffix(6);
                let candidate = format!("{stem}-restored-{ts}-{rand_hex}.md");
                if !self.abs_path(&candidate).exists() {
                    dest_rel = candidate;
                    break;
                }
            }
        }
        let dest_abs = self.abs_path(&dest_rel);
        if let Some(parent) = dest_abs.parent() {
            fs::create_dir_all(parent)?;
        }
        // No-clobber move using hard_link + remove_file (falls back to copy+remove if cross-device).
        move_no_clobber(&src_abs, &dest_abs)?;
        if let Err(err) = self.index_file_from_disk(&dest_rel) {
            let _ = move_no_clobber(&dest_abs, &src_abs);
            return Err(err);
        }
        cleanup_empty_trash_parents(&self.root.join(INTERNAL_DIR).join("trash"), src_abs.parent());
        self.read_note(&dest_rel)
    }

    /// Permanently delete a single item from `.bitop/trash/`.
    pub fn purge_trash_item(&self, trash_rel: &str) -> VaultResult<PurgeTrashResult> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let (clean, orig_path) = validate_trash_rel_path(trash_rel)?;
        let abs = self.root.join(&clean);
        if !abs.is_file() {
            return Err(VaultError::NotFound(clean));
        }
        let title = fs::read_to_string(&abs)
            .ok()
            .map(|raw| parse_markdown(&orig_path, &raw).title)
            .unwrap_or_else(|| orig_path.clone());
        fs::remove_file(&abs)?;
        cleanup_empty_trash_parents(&self.root.join(INTERNAL_DIR).join("trash"), abs.parent());
        Ok(PurgeTrashResult {
            purged_count: 1,
            purged_paths: vec![clean],
            purged_titles: vec![title],
        })
    }

    /// Permanently delete all items in `.bitop/trash/`.
    pub fn empty_trash(&self) -> VaultResult<PurgeTrashResult> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let items = self.list_trash()?;
        let mut purged = Vec::with_capacity(items.len());
        let mut titles = Vec::with_capacity(items.len());
        let trash_root = self.root.join(INTERNAL_DIR).join("trash");
        for item in items {
            let abs = self.root.join(&item.trash_path);
            if abs.is_file() {
                let title = fs::read_to_string(&abs)
                    .ok()
                    .map(|raw| parse_markdown(&item.original_path, &raw).title)
                    .unwrap_or_else(|| item.original_path.clone());
                fs::remove_file(&abs)?;
                purged.push(item.trash_path);
                titles.push(title);
            }
        }
        if trash_root.is_dir() {
            let _ = fs::remove_dir_all(&trash_root);
        }
        Ok(PurgeTrashResult {
            purged_count: purged.len(),
            purged_paths: purged,
            purged_titles: titles,
        })
    }

    /// Save a vault-local binary attachment (e.g. pasted image) into `attachments/`.
    pub fn save_attachment(&self, filename: &str, bytes: &[u8]) -> VaultResult<String> {
        const MAX_BYTES: usize = 10 * 1024 * 1024;
        if bytes.is_empty() {
            return Err(VaultError::InvalidArgument("attachment is empty".into()));
        }
        if bytes.len() > MAX_BYTES {
            return Err(VaultError::InvalidArgument(
                "attachment exceeds 10 MiB limit".into(),
            ));
        }
        let ext = Path::new(filename)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_else(|| "png".into());
        if !matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "pdf"
        ) {
            return Err(VaultError::InvalidArgument(format!(
                "unsupported attachment extension '.{ext}'"
            )));
        }
        let raw_stem = Path::new(filename)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("paste");
        let clean_stem = slugify(raw_stem);
        let ts = Utc::now().format("%Y%m%d-%H%M%S");
        let dir = self.root.join("attachments");
        fs::create_dir_all(&dir)?;

        let mut candidate = format!("attachments/{ts}-{clean_stem}.{ext}");
        let mut n = 2usize;
        while self.root.join(&candidate).exists() {
            candidate = format!("attachments/{ts}-{clean_stem}-{n}.{ext}");
            n += 1;
        }
        atomic_write_file(&self.root.join(&candidate), bytes)?;
        Ok(candidate)
    }

    /// Read a vault-local attachment from `attachments/` safely.
    pub fn read_attachment(&self, rel: &str) -> VaultResult<(Vec<u8>, &'static str)> {
        let clean = rel.trim().replace('\\', "/").trim_start_matches('/').to_string();
        if clean.is_empty()
            || clean
                .split('/')
                .any(|s| s.is_empty() || s == "." || s == ".." || s.starts_with('.'))
        {
            return Err(VaultError::InvalidPath(
                rel.to_string(),
                "invalid attachment path".into(),
            ));
        }
        let rel_with_dir = if clean.starts_with("attachments/") {
            clean
        } else {
            format!("attachments/{clean}")
        };
        let abs = self.root.join(&rel_with_dir);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel_with_dir));
        }
        let mime = match abs
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref()
        {
            Some("png") => "image/png",
            Some("jpg") | Some("jpeg") => "image/jpeg",
            Some("gif") => "image/gif",
            Some("webp") => "image/webp",
            Some("pdf") => "application/pdf",
            _ => "application/octet-stream",
        };
        Ok((fs::read(abs)?, mime))
    }

    pub fn get_backlinks(&self, raw_path: &str) -> VaultResult<Vec<Backlink>> {
        let rel = normalize_note_path(raw_path)?;
        if !self.abs_path(&rel).is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.index.get_backlinks(&rel)
    }

    /// Find notes that mention this note's title or aliases as a whole-word phrase in Markdown prose
    /// (excluding code blocks, inline code, and existing links).
    pub fn find_unlinked_mentions(&self, raw_path: &str, limit: usize) -> VaultResult<Vec<SearchHit>> {
        let note = self.read_note(raw_path)?;
        let mut needles: Vec<String> = Vec::new();
        let title = note.title.trim();
        if title.len() >= 3 {
            needles.push(title.to_string());
        }
        for alias in &note.aliases {
            let a = alias.trim();
            if a.len() >= 3 && !needles.iter().any(|x| x.eq_ignore_ascii_case(a)) {
                needles.push(a.to_string());
            }
        }
        if needles.is_empty() {
            return Ok(Vec::new());
        }

        let linked_sources: HashSet<String> = note
            .backlinks
            .iter()
            .map(|b| b.source_path.clone())
            .collect();

        let candidates = self.index.find_phrase_candidates(&needles, &note.path, 200)?;
        let capped = limit.clamp(1, 50);
        let mut results = Vec::new();
        for cand in candidates {
            if linked_sources.contains(&cand.path) {
                continue;
            }
            if let Some(snippet) = find_prose_mention(&cand.body, &needles) {
                results.push(SearchHit {
                    path: cand.path,
                    title: cand.title,
                    snippet,
                    tags: cand.tags,
                    score: 1.0,
                });
                if results.len() >= capped {
                    break;
                }
            }
        }
        Ok(results)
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
            aliases: parsed.aliases,
            starred: parsed.starred,
            headings: parsed.headings,
            outgoing_links,
            backlinks,
            modified_at,
            modified_at_iso: unix_to_iso(modified_at),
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
        self.create_note_checked(raw_path, content, frontmatter, overwrite, None, false)
    }

    pub fn create_note_checked(
        &self,
        raw_path: &str,
        content: &str,
        frontmatter: Option<&Map<String, Value>>,
        overwrite: bool,
        expected_revision: Option<&str>,
        require_revision_on_overwrite: bool,
    ) -> VaultResult<Note> {
        self.create_note_checked_with_status(
            raw_path,
            content,
            frontmatter,
            overwrite,
            expected_revision,
            require_revision_on_overwrite,
        )
        .map(|(note, _)| note)
    }

    pub fn create_note_checked_with_status(
        &self,
        raw_path: &str,
        content: &str,
        frontmatter: Option<&Map<String, Value>>,
        overwrite: bool,
        expected_revision: Option<&str>,
        require_revision_on_overwrite: bool,
    ) -> VaultResult<(Note, bool)> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        let existed = abs.exists();
        if existed {
            if !overwrite {
                return Err(VaultError::AlreadyExists(rel));
            }
            if require_revision_on_overwrite && expected_revision.is_none() {
                return Err(VaultError::InvalidArgument(
                    "overwriting an existing note requires expected_revision from read_note (or force=true)".into(),
                ));
            }
            self.verify_revision(&rel, &abs, expected_revision)?;
        }

        validate_frontmatter(content)?;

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
        let note = self.read_note(&rel)?;
        Ok((note, !existed))
    }

    pub fn update_note(
        &self,
        raw_path: &str,
        content: &str,
        expected_revision: Option<&str>,
    ) -> VaultResult<Note> {
        let (note, _) = self.update_note_with_status(raw_path, content, expected_revision)?;
        Ok(note)
    }

    /// Update a note and return `(Note, changed)` where `changed == false` when the exact bytes
    /// were already on disk (idempotent no-op / keepalive replay), avoiding duplicate activity logs.
    pub fn update_note_with_status(
        &self,
        raw_path: &str,
        content: &str,
        expected_revision: Option<&str>,
    ) -> VaultResult<(Note, bool)> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }
        let existing_bytes = fs::read(&abs)?;
        if let Err(err) = self.verify_revision(&rel, &abs, expected_revision) {
            // Idempotent replay protection: if the exact same bytes are already on disk
            // (e.g. a mobile keepalive save already landed), treat it as success instead of a false 409.
            if matches!(err, VaultError::RevisionConflict { .. })
                && existing_bytes.as_slice() == content.as_bytes()
            {
                return Ok((self.read_note(&rel)?, false));
            }
            return Err(err);
        }
        if existing_bytes.as_slice() == content.as_bytes() {
            return Ok((self.read_note(&rel)?, false));
        }
        validate_frontmatter(content)?;
        self.write_and_index(&rel, content)?;
        Ok((self.read_note(&rel)?, true))
    }

    /// Precise find-and-replace inside a note with match-count verification and optimistic concurrency.
    pub fn replace_text(
        &self,
        raw_path: &str,
        old_text: &str,
        new_text: &str,
        expected_count: Option<usize>,
        expected_revision: Option<&str>,
    ) -> VaultResult<ReplaceTextResult> {
        if old_text.is_empty() {
            return Err(VaultError::InvalidArgument(
                "old_text cannot be empty".into(),
            ));
        }
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.verify_revision(&rel, &abs, expected_revision)?;

        let existing = fs::read_to_string(&abs)?;
        let found = existing.matches(old_text).count();
        let wanted = expected_count.unwrap_or(1);
        if wanted > 0 && found != wanted {
            return Err(VaultError::TextReplaceMismatch {
                path: rel,
                expected: wanted,
                found,
            });
        }
        if found == 0 {
            return Err(VaultError::TextReplaceMismatch {
                path: rel,
                expected: wanted.max(1),
                found: 0,
            });
        }

        let updated = existing.replace(old_text, new_text);
        validate_frontmatter(&updated)?;
        self.write_and_index(&rel, &updated)?;
        let note = self.read_note(&rel)?;
        Ok(ReplaceTextResult {
            path: rel,
            replacements: found,
            note,
        })
    }

    pub fn append_to_note(
        &self,
        raw_path: &str,
        text: &str,
        expected_revision: Option<&str>,
        create_if_missing: bool,
    ) -> VaultResult<Note> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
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
            validate_frontmatter(&initial)?;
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
        self.edit_section_with_options(
            raw_path,
            heading,
            new_content,
            &EditSectionOptions {
                mode,
                create_if_missing,
                include_subsections: false,
                occurrence: None,
            },
            expected_revision,
        )
    }

    pub fn edit_section_with_options(
        &self,
        raw_path: &str,
        heading: &str,
        new_content: &str,
        opts: &EditSectionOptions,
        expected_revision: Option<&str>,
    ) -> VaultResult<Note> {
        self.edit_section_with_options_and_status(
            raw_path,
            heading,
            new_content,
            opts,
            expected_revision,
        )
        .map(|(note, _)| note)
    }

    pub fn edit_section_with_options_and_status(
        &self,
        raw_path: &str,
        heading: &str,
        new_content: &str,
        opts: &EditSectionOptions,
        expected_revision: Option<&str>,
    ) -> VaultResult<(Note, bool)> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.verify_revision(&rel, &abs, expected_revision)?;
        let existing = fs::read_to_string(&abs)?;
        let updated = edit_section_with_options(&rel, &existing, heading, new_content, opts)?;
        if updated == existing {
            let note = self.read_note(&rel)?;
            return Ok((note, false));
        }
        self.write_and_index(&rel, &updated)?;
        let note = self.read_note(&rel)?;
        Ok((note, true))
    }

    /// Rename a heading inside a note and optionally rewrite `[[note#Old Heading]]` backlinks.
    pub fn rename_heading(
        &self,
        raw_path: &str,
        heading: &str,
        new_heading: &str,
        occurrence: Option<usize>,
        update_links: bool,
        expected_revision: Option<&str>,
    ) -> VaultResult<RenameHeadingResult> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.verify_revision(&rel, &abs, expected_revision)?;

        let existing = fs::read_to_string(&abs)?;
        let (
            updated,
            old_heading,
            matched_occurrence,
            total_same_before,
            new_prior_same_slug,
            new_total_same_slug_before,
        ) = rename_heading_in_markdown(&rel, &existing, heading, new_heading, occurrence)?;
        let clean_new = new_heading.trim().trim_start_matches('#').trim().to_string();

        let canonical_lookup = if update_links {
            build_canonical_target_map(&self.index.all_notes_for_lookup()?)
        } else {
            std::collections::HashMap::new()
        };
        let backlinks = if update_links {
            self.index.get_backlinks(&rel)?
        } else {
            Vec::new()
        };

        self.write_and_index(&rel, &updated)?;

        let mut updated_notes = Vec::new();
        let mut links_rewritten = 0usize;
        if update_links {
            let mut candidate_sources: Vec<String> = Vec::with_capacity(backlinks.len() + 1);
            // Include the note itself so same-note `[[#Old Heading]]` / `[jump](#Old%20Heading)` links update too.
            candidate_sources.push(rel.clone());
            for bl in backlinks {
                candidate_sources.push(bl.source_path);
            }
            let mut seen = HashSet::new();
            for source_path in candidate_sources {
                if !seen.insert(source_path.clone()) {
                    continue;
                }
                let src_abs = self.abs_path(&source_path);
                if !src_abs.is_file() {
                    continue;
                }
                let raw = fs::read_to_string(&src_abs)?;
                let (rewritten, count) = rewrite_heading_links_canonical(
                    &raw,
                    &source_path,
                    &rel,
                    &old_heading,
                    &clean_new,
                    matched_occurrence,
                    total_same_before,
                    new_prior_same_slug,
                    new_total_same_slug_before,
                    &canonical_lookup,
                );
                if count > 0 {
                    self.write_and_index(&source_path, &rewritten)?;
                    links_rewritten += count;
                    updated_notes.push(source_path);
                }
            }
        }

        let mut warnings = Vec::new();
        if new_total_same_slug_before > 0 {
            warnings.push(format!(
                "Target note '{}' now contains multiple headings matching '{}'; any [[wikilink#{}]] will resolve to the first occurrence (Markdown #h- slug anchors were disambiguated).",
                rel, clean_new, clean_new
            ));
        }

        let note = self.read_note(&rel)?;
        Ok(RenameHeadingResult {
            path: rel,
            old_heading,
            new_heading: clean_new,
            updated_notes,
            links_rewritten,
            warnings,
            note,
        })
    }

    pub fn update_frontmatter(
        &self,
        raw_path: &str,
        set: &Map<String, Value>,
        remove: &[String],
        expected_revision: Option<&str>,
    ) -> VaultResult<Note> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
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
        self.move_note_checked(old_raw_path, new_raw_path, rewrite_links, None)
    }

    pub fn move_note_checked(
        &self,
        old_raw_path: &str,
        new_raw_path: &str,
        rewrite_links: bool,
        expected_revision: Option<&str>,
    ) -> VaultResult<MoveNoteResult> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let old_rel = normalize_note_path(old_raw_path)?;
        let new_rel = normalize_note_path(new_raw_path)?;
        let old_abs = self.abs_path(&old_rel);
        if !old_abs.is_file() {
            return Err(VaultError::NotFound(old_rel));
        }
        self.verify_revision(&old_rel, &old_abs, expected_revision)?;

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

        let new_abs = self.abs_path(&new_rel);
        if new_abs.exists() {
            return Err(VaultError::AlreadyExists(new_rel));
        }

        let (pre_move_lookup, pre_move_exact_lookup) = if rewrite_links {
            let entries = self.index.all_notes_for_lookup()?;
            (
                build_canonical_target_map(&entries),
                build_exact_path_map(&entries),
            )
        } else {
            (
                std::collections::HashMap::new(),
                std::collections::HashMap::new(),
            )
        };
        let backlinks = if rewrite_links {
            self.index.get_backlinks(&old_rel)?
        } else {
            Vec::new()
        };

        if let Some(parent) = new_abs.parent() {
            fs::create_dir_all(parent)?;
        }
        move_no_clobber(&old_abs, &new_abs)?;
        if let Err(err) = self
            .index
            .remove_note(&old_rel)
            .and_then(|()| self.index_file_from_disk(&new_rel))
        {
            let _ = move_no_clobber(&new_abs, &old_abs);
            let _ = self.index_file_from_disk(&old_rel);
            return Err(err);
        }

        self.cleanup_empty_non_para_parents(old_abs.parent());

        let (updated_notes, links_rewritten) = if rewrite_links {
            let post_move_lookup = build_canonical_target_map(&self.index.all_notes_for_lookup()?);
            self.rewrite_links_after_move_locked(
                &old_rel,
                &new_rel,
                &pre_move_lookup,
                &pre_move_exact_lookup,
                &post_move_lookup,
                backlinks,
            )?
        } else {
            (Vec::new(), 0)
        };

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

    fn rewrite_links_after_move_locked(
        &self,
        old_rel: &str,
        new_rel: &str,
        pre_move_lookup: &std::collections::HashMap<String, String>,
        pre_move_exact_lookup: &std::collections::HashMap<String, String>,
        post_move_lookup: &std::collections::HashMap<String, String>,
        backlinks: Vec<Backlink>,
    ) -> VaultResult<(Vec<String>, usize)> {
        let mut updated_notes = Vec::new();
        let mut updated_set = HashSet::new();
        let mut links_rewritten = 0usize;

        // 1. Rewrite outgoing relative Markdown links INSIDE the moved note when its folder changed.
        if Path::new(old_rel).parent() != Path::new(new_rel).parent() {
            let moved_abs = self.abs_path(new_rel);
            if moved_abs.is_file() {
                let raw = fs::read_to_string(&moved_abs)?;
                let (rewritten, out_count) = rewrite_outgoing_relative_md_links_for_move(
                    &raw,
                    old_rel,
                    new_rel,
                    pre_move_exact_lookup,
                );
                if out_count > 0 {
                    self.write_and_index(new_rel, &rewritten)?;
                    links_rewritten += out_count;
                    if updated_set.insert(new_rel.to_string()) {
                        updated_notes.push(new_rel.to_string());
                    }
                }
            }
        }

        // 2. Rewrite incoming backlinks (both wikilinks and relative Markdown links) in other notes.
        let mut seen_sources = HashSet::new();
        for bl in backlinks {
            let source = if bl.source_path == old_rel {
                new_rel.to_string()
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
            let (rewritten, count) = rewrite_links_for_move(
                &raw,
                &source,
                old_rel,
                new_rel,
                pre_move_lookup,
                post_move_lookup,
            );
            if count > 0 {
                self.write_and_index(&source, &rewritten)?;
                links_rewritten += count;
                if updated_set.insert(source.clone()) {
                    updated_notes.push(source);
                }
            }
        }
        Ok((updated_notes, links_rewritten))
    }

    /// Remove empty non-PARA subdirectories left behind after moving or deleting a note.
    fn cleanup_empty_non_para_parents(&self, start: Option<&Path>) {
        let para_dirs: HashSet<String> = self
            .config
            .para
            .all_folders()
            .into_iter()
            .map(|(_, f)| f.to_string())
            .filter(|f| !f.is_empty())
            .collect();
        let mut curr = start;
        while let Some(dir) = curr {
            if dir == self.root || !dir.starts_with(&self.root) {
                break;
            }
            if let Ok(rel) = dir.strip_prefix(&self.root) {
                let rel_str = rel
                    .components()
                    .filter_map(|c| match c {
                        Component::Normal(s) => s.to_str(),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("/");
                if rel_str.is_empty() || para_dirs.contains(&rel_str) {
                    break;
                }
            }
            if fs::remove_dir(dir).is_err() {
                break;
            }
            curr = dir.parent();
        }
    }

    pub fn delete_note(&self, raw_path: &str, permanent: bool) -> VaultResult<DeleteNoteResult> {
        self.delete_note_checked(raw_path, permanent, None)
    }

    pub fn delete_note_checked(
        &self,
        raw_path: &str,
        permanent: bool,
        expected_revision: Option<&str>,
    ) -> VaultResult<DeleteNoteResult> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let rel = normalize_note_path(raw_path)?;
        let abs = self.abs_path(&rel);
        if !abs.is_file() {
            return Err(VaultError::NotFound(rel));
        }
        self.verify_revision(&rel, &abs, expected_revision)?;

        let title = fs::read_to_string(&abs)
            .map(|raw| parse_markdown(&rel, &raw).title)
            .unwrap_or_else(|_| rel.clone());

        let trash_path = if permanent {
            let backup = fs::read(&abs)?;
            fs::remove_file(&abs)?;
            if let Err(err) = self.index.remove_note(&rel) {
                let _ = atomic_write_file(&abs, &backup);
                return Err(err);
            }
            None
        } else {
            let (trash_rel, trash_abs) = loop {
                let ts = Utc::now().format("%Y%m%dT%H%M%S%3fZ");
                let suffix = random_hex_suffix(8);
                let candidate_rel = format!("{INTERNAL_DIR}/trash/{ts}-{suffix}/{rel}");
                let candidate_abs = self.root.join(&candidate_rel);
                if !candidate_abs.exists() {
                    break (candidate_rel, candidate_abs);
                }
            };
            if let Some(parent) = trash_abs.parent() {
                fs::create_dir_all(parent)?;
            }
            move_no_clobber(&abs, &trash_abs)?;
            if let Err(err) = self.index.remove_note(&rel) {
                let _ = move_no_clobber(&trash_abs, &abs);
                return Err(err);
            }
            Some(trash_rel)
        };

        self.cleanup_empty_non_para_parents(abs.parent());

        let _ = self.events.send(VaultEvent::NoteDeleted { path: rel.clone() });

        Ok(DeleteNoteResult {
            path: rel,
            title,
            trash_path,
            permanent,
        })
    }

    pub fn daily_note(
        &self,
        date: Option<&str>,
        folder: Option<&str>,
        append: Option<&str>,
    ) -> VaultResult<Note> {
        let (note, _) = self.daily_note_with_status(date, folder, append)?;
        Ok(note)
    }

    /// Atomically get, create, or append to a daily note under `write_lock`.
    /// Defaults to the server's local date (matching the web UI) and returns `(Note, created)`.
    pub fn daily_note_with_status(
        &self,
        date: Option<&str>,
        folder: Option<&str>,
        append: Option<&str>,
    ) -> VaultResult<(Note, bool)> {
        let _guard = self.write_lock.lock().expect("write lock poisoned");
        let resolved_date = match date {
            Some(d) => {
                NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").map_err(|e| {
                    VaultError::InvalidArgument(format!("date must be YYYY-MM-DD: {e}"))
                })?
            }
            None => Local::now().date_naive(),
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
        let mut created = false;
        if !abs.is_file() {
            let initial = format!(
                "---\ndate: {date_str}\ntags:\n  - daily\n---\n\n# {date_str}\n\n## Notes\n\n"
            );
            self.write_and_index(&rel, &initial)?;
            created = true;
        }

        if let Some(text) = append
            && !text.trim().is_empty()
        {
            let mut existing = fs::read_to_string(&abs)?;
            if !existing.is_empty() && !existing.ends_with('\n') {
                existing.push('\n');
            }
            existing.push_str(text);
            if !existing.ends_with('\n') {
                existing.push('\n');
            }
            self.write_and_index(&rel, &existing)?;
        }

        Ok((self.read_note(&rel)?, created))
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
        let previous_bytes = if abs.is_file() {
            fs::read(&abs).ok()
        } else {
            None
        };

        atomic_write_file(&abs, content.as_bytes())?;

        let revision = compute_revision(content.as_bytes());
        let parsed = parse_markdown(rel, content);
        let (modified_at, size_bytes) = file_metadata_info(&abs, content.len() as u64);

        if let Err(err) = self.index.upsert_note(&IndexedNoteInput {
            path: rel,
            revision: &revision,
            modified_at,
            size_bytes,
            parsed: &parsed,
        }) {
            // Roll back disk write so disk and index never silently diverge.
            if let Some(prev) = previous_bytes {
                let _ = atomic_write_file(&abs, &prev);
            } else {
                let _ = fs::remove_file(&abs);
            }
            return Err(err);
        }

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

/// Durable atomic write: write to sibling temp file, fsync file, rename, fsync parent directory.
fn atomic_write_file(dest: &Path, bytes: &[u8]) -> VaultResult<()> {
    let parent = dest.parent().ok_or_else(|| {
        VaultError::InvalidArgument("destination path has no parent directory".into())
    })?;
    fs::create_dir_all(parent)?;

    let tmp_name = format!(
        ".bitop-tmp-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
        random_hex_suffix(6),
    );
    let tmp_path = parent.join(tmp_name);

    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }

    if let Err(err) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }

    #[cfg(unix)]
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }

    Ok(())
}

/// Move a file without clobbering an existing destination.
fn move_no_clobber(src: &Path, dest: &Path) -> VaultResult<()> {
    if dest.exists() {
        return Err(VaultError::AlreadyExists(dest.display().to_string()));
    }
    match fs::hard_link(src, dest) {
        Ok(()) => {
            if let Err(err) = fs::remove_file(src) {
                let _ = fs::remove_file(dest);
                return Err(err.into());
            }
            Ok(())
        }
        Err(_) => {
            // Cross-device or filesystem without hard links: copy + remove.
            if dest.exists() {
                return Err(VaultError::AlreadyExists(dest.display().to_string()));
            }
            let bytes = fs::read(src)?;
            atomic_write_file(dest, &bytes)?;
            fs::remove_file(src)?;
            Ok(())
        }
    }
}

fn validate_trash_rel_path(trash_rel: &str) -> VaultResult<(String, String)> {
    let clean = trash_rel.trim().replace('\\', "/");
    let prefix = format!("{INTERNAL_DIR}/trash/");
    let Some(after_prefix) = clean.strip_prefix(&prefix) else {
        return Err(VaultError::InvalidPath(
            trash_rel.to_string(),
            "must be inside .bitop/trash/".into(),
        ));
    };
    if after_prefix.split('/').any(|s| s == ".." || s.is_empty()) {
        return Err(VaultError::InvalidPath(
            trash_rel.to_string(),
            "invalid trash path".into(),
        ));
    }
    let Some((_, orig_part)) = after_prefix.split_once('/') else {
        return Err(VaultError::InvalidPath(
            trash_rel.to_string(),
            "missing original note path".into(),
        ));
    };
    let orig = orig_part.to_string();
    Ok((clean, orig))
}

fn cleanup_empty_trash_parents(trash_root: &Path, start: Option<&Path>) {
    let mut curr = start;
    while let Some(dir) = curr {
        if dir == trash_root || !dir.starts_with(trash_root) {
            break;
        }
        if fs::remove_dir(dir).is_err() {
            break;
        }
        curr = dir.parent();
    }
}

/// Convert a trash folder timestamp like `20261208T044907762Z-761fd542` into ISO-8601 `2026-12-08T04:49:07.762Z`.
fn format_trash_dir_iso(ts_dir: &str) -> String {
    let base = ts_dir.split('-').next().unwrap_or(ts_dir);
    if base.len() >= 16 && base.as_bytes().get(8) == Some(&b'T') {
        let y = &base[0..4];
        let mo = &base[4..6];
        let d = &base[6..8];
        let h = &base[9..11];
        let mi = &base[11..13];
        let s = &base[13..15];
        let rest = &base[15..];
        if rest.len() == 4 && rest.ends_with('Z') {
            return format!("{y}-{mo}-{d}T{h}:{mi}:{s}.{}Z", &rest[..3]);
        }
        return format!("{y}-{mo}-{d}T{h}:{mi}:{s}Z");
    }
    ts_dir.to_string()
}

fn random_hex_suffix(len: usize) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut rng = rand::rng();
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        let idx = rng.random_range(0..16);
        out.push(HEX[idx] as char);
    }
    out
}

/// Validate and normalize a vault-relative Markdown note path (always POSIX `/` and `.md`).
/// Rejects absolute paths, path traversal (`..`), and hidden/internal paths.
pub fn normalize_note_path(raw: &str) -> VaultResult<String> {
    let raw_trimmed = raw.trim();
    if raw_trimmed.is_empty() {
        return Err(VaultError::InvalidPath(
            raw.to_string(),
            "path cannot be empty".into(),
        ));
    }
    if raw_trimmed.starts_with('/') || raw_trimmed.starts_with('\\') {
        return Err(VaultError::InvalidPath(
            raw.to_string(),
            "absolute paths are not allowed; use a vault-relative path (e.g. '10-projects/note.md')".into(),
        ));
    }
    let normalized = raw_trimmed.replace('\\', "/");

    let mut segments = Vec::new();
    for seg in normalized.split('/') {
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
                "null byte in path".into(),
            ));
        }
        segments.push(seg.to_string());
    }

    if segments.is_empty() {
        return Err(VaultError::InvalidPath(
            raw.to_string(),
            "path cannot be empty".into(),
        ));
    }

    if let Some(last) = segments.last_mut() {
        if last.ends_with(".MD") {
            let stem = last.trim_end_matches(".MD").to_string();
            *last = format!("{stem}.md");
        } else if !last.ends_with(".md") {
            last.push_str(".md");
        }
    }

    Ok(segments.join("/"))
}

pub fn compute_revision(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn file_metadata_info(path: &Path, fallback_size: u64) -> (i64, u64) {
    match fs::metadata(path) {
        Ok(meta) => {
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or_else(|| Utc::now().timestamp());
            (modified, meta.len())
        }
        Err(_) => (Utc::now().timestamp(), fallback_size),
    }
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
        "note".into()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn crud_search_backlinks_move_and_archive_work() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        let alpha = vault
            .create_note(
                "10-projects/alpha",
                "---\naliases: [AlphaAlias]\n---\n# Alpha\n\n## Tasks\n- [ ] Ship MVP\n\n### Subtasks\n- [ ] Keep this\n",
                None,
                false,
            )
            .unwrap();
        assert_eq!(alpha.path, "10-projects/alpha.md");

        let _beta = vault
            .create_note(
                "20-areas/beta.md",
                "# Beta\n\nRelated to [[10-projects/alpha]], [[AlphaAlias]], and [rel](../10-projects/alpha.md#Tasks) and #homelab.\n",
                None,
                false,
            )
            .unwrap();

        let backlinks = vault.get_backlinks("10-projects/alpha.md").unwrap();
        assert!(!backlinks.is_empty());
        assert!(backlinks.iter().all(|b| b.source_path == "20-areas/beta.md"));

        // Revision conflict check
        let err = vault
            .update_note("10-projects/alpha.md", "# Alpha\nChanged", Some("bad-rev"))
            .unwrap_err();
        assert!(matches!(err, VaultError::RevisionConflict { .. }));

        // Edit section preserves child subsection on replace!
        let edited = vault
            .edit_section(
                "10-projects/alpha.md",
                "Tasks",
                "- [x] Ship MVP",
                SectionEditMode::Replace,
                false,
                Some(&alpha.revision),
            )
            .unwrap();
        assert!(edited.content.contains("- [x] Ship MVP"));
        assert!(edited.content.contains("### Subtasks\n- [ ] Keep this"));

        // Archive rewrites path wikilinks AND relative Markdown links while keeping still-valid alias wikilinks intact!
        let archived = vault.archive_note("10-projects/alpha.md", true).unwrap();
        assert_eq!(archived.new_path, "40-archive/alpha.md");
        assert_eq!(archived.links_rewritten, 2);
        assert_eq!(
            archived.note.frontmatter.get("status").and_then(|v| v.as_str()),
            Some("archived")
        );

        let beta_after = vault.read_note("20-areas/beta.md").unwrap();
        assert!(beta_after.content.contains("[[40-archive/alpha]]"));
        assert!(beta_after.content.contains("[[AlphaAlias]]"));
        assert!(beta_after.content.contains("[rel](../40-archive/alpha.md#Tasks)"));
        assert_eq!(vault.stats().unwrap().unresolved_link_count, 0);

        let hits = vault.search_notes("Ship MVP", None, None, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "40-archive/alpha.md");
    }

    #[test]
    fn move_and_rename_heading_handle_markdown_links_and_alias_collisions() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        // Note A has an alias matching Note B's filename stem ("note-b")!
        vault
            .create_note(
                "00-inbox/note-a.md",
                "---\naliases: [note-b, UniqueA]\n---\n# Note A\n\n## Old Heading\nBody A.\n\nSee [[#Old Heading]] and [self](#Old%20Heading).\n",
                None,
                false,
            )
            .unwrap();
        vault
            .create_note(
                "00-inbox/note-b.md",
                "# Note B\n\n## Old Heading\nBody B.\n",
                None,
                false,
            )
            .unwrap();
        vault
            .create_note(
                "00-inbox/linker.md",
                "# Linker\n\n- A path: [[00-inbox/note-a#Old Heading]]\n- A alias: [[UniqueA#Old Heading]]\n- A md: [md](note%2Da.md#Old%20Heading \"Title\")\n- B stem (must NOT be corrupted!): [[note-b#Old Heading]]\n- B md (must NOT be corrupted!): [b](note-b.md#Old%20Heading)\n",
                None,
                false,
            )
            .unwrap();

        // Rename Note A's heading -> must rewrite A's wikilinks, A's Markdown link, and A's self links,
        // while leaving Note B's links completely untouched!
        let renamed = vault
            .rename_heading("00-inbox/note-a.md", "Old Heading", "New Heading", None, true, None)
            .unwrap();
        assert!(renamed.links_rewritten >= 5);

        let linker = vault.read_note("00-inbox/linker.md").unwrap();
        assert!(linker.content.contains("[[00-inbox/note-a#New Heading]]"));
        assert!(linker.content.contains("[[UniqueA#New Heading]]"));
        assert!(linker.content.contains(r#"[md](note%2Da.md#New%20Heading "Title")"#));
        // Unrelated Note B links MUST stay `#Old Heading`!
        assert!(linker.content.contains("[[note-b#Old Heading]]"));
        assert!(linker.content.contains("[b](note-b.md#Old%20Heading)"));

        let note_a = vault.read_note("00-inbox/note-a.md").unwrap();
        assert!(note_a.content.contains("[[#New Heading]]"));
        assert!(note_a.content.contains("[self](#New%20Heading)"));

        // Now move Note A -> 10-projects/note-a-moved.md
        let moved = vault
            .move_note("00-inbox/note-a.md", "10-projects/note-a-moved.md", true)
            .unwrap();
        assert_eq!(moved.links_rewritten, 2); // path wikilink + markdown link; UniqueA stays clean!
        let linker2 = vault.read_note("00-inbox/linker.md").unwrap();
        assert!(linker2.content.contains("[[10-projects/note-a-moved#New Heading]]"));
        assert!(linker2.content.contains("[[UniqueA#New Heading]]"));
        assert!(linker2.content.contains(r#"[md](../10-projects/note-a-moved.md#New%20Heading "Title")"#));
        assert_eq!(vault.stats().unwrap().unresolved_link_count, 0);

        // Pagination total check
        let (page, total) = vault
            .list_notes_paged(&ListNotesFilter {
                limit: Some(2),
                offset: Some(0),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(page.len(), 2);
        assert_eq!(total, 3);

        // Vault stats must not leak absolute host path
        let stats = vault.stats().unwrap();
        assert!(!stats.vault_path.starts_with('/'));
    }

    #[test]
    fn move_rewrites_outgoing_md_links_and_duplicate_heading_rename_preserves_first() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        vault
            .create_note(
                "00-inbox/sub/sibling.md",
                "# Sibling\n\nBody.\n",
                None,
                false,
            )
            .unwrap();
        vault
            .create_note(
                "00-inbox/sub/src.md",
                "# Source\n\nSee [sib](sibling.md) and [broken](../../sibling.md).\n",
                None,
                false,
            )
            .unwrap();
        // Before move: `sibling.md` resolves; `../../sibling.md` escapes root and MUST stay unresolved!
        let before = vault.read_note("00-inbox/sub/src.md").unwrap();
        assert_eq!(before.outgoing_links[0].target_path.as_deref(), Some("00-inbox/sub/sibling.md"));
        assert_eq!(before.outgoing_links[1].target_path, None);

        // Move `00-inbox/sub/src.md` up to `00-inbox/src.md` -> outgoing `[sib](sibling.md)` becomes `[sib](sub/sibling.md)`!
        let moved = vault
            .move_note("00-inbox/sub/src.md", "00-inbox/src.md", true)
            .unwrap();
        assert!(moved.links_rewritten >= 1);
        let after = vault.read_note("00-inbox/src.md").unwrap();
        assert!(after.content.contains("[sib](sub/sibling.md)"));
        assert_eq!(after.outgoing_links[0].target_path.as_deref(), Some("00-inbox/sub/sibling.md"));
        assert_eq!(after.outgoing_links[1].target_path, None);

        // Duplicate heading rename (occurrence: 2 of 3):
        // - Occurrence 1 (`[[#Repeat]]` and `[first](#repeat)`) MUST remain untouched!
        // - Occurrence 2 (`[second](#h-repeat-1)`) updates to `#h-second-renamed`!
        // - Occurrence 3 (`[third](#h-repeat-2)`) shifts down to `#h-repeat-1`!
        vault
            .create_note(
                "00-inbox/dup-head.md",
                "# Dup Head\n\nSee [[#Repeat]], [first](#repeat), [second](#h-repeat-1), [third](#h-repeat-2).\n\n## Repeat\nFirst.\n\n## Repeat\nSecond.\n\n## Repeat\nThird.\n",
                None,
                false,
            )
            .unwrap();
        let renamed = vault
            .rename_heading("00-inbox/dup-head.md", "Repeat", "Second Renamed", Some(2), true, None)
            .unwrap();
        assert_eq!(renamed.links_rewritten, 2);
        let dup_after = vault.read_note("00-inbox/dup-head.md").unwrap();
        assert!(dup_after.content.contains("[[#Repeat]]"));
        assert!(dup_after.content.contains("[first](#repeat)"));
        assert!(dup_after.content.contains("[second](#h-second-renamed)"));
        assert!(dup_after.content.contains("[third](#h-repeat-1)"));
        assert!(dup_after.content.contains("## Repeat\nFirst."));
        assert!(dup_after.content.contains("## Second Renamed\nSecond."));
        assert!(dup_after.content.contains("## Repeat\nThird."));

        // Reference-style Markdown link definitions (no-space, multiline, and standard) are indexed AND rewritten on move,
        // while prose `[Update]: meeting moved to Friday` is NOT indexed as a broken link, and `[x](#anchor)` is NOT indexed as a tag!
        vault
            .create_note(
                "00-inbox/ref-src.md",
                "# Ref Src\n\nSee [Jump][r1], [NoSp][r2], [Multi][r3], [Anchor](#fn-reference), and (#real-tag).\n\n[Update]: meeting moved to Friday\n\n[r1]: sub/sibling.md \"Sib\"\n[r2]:sub/sibling.md\n[r3]:\n  sub/sibling.md \"Multi\"\n",
                None,
                false,
            )
            .unwrap();
        let ref_before = vault.read_note("00-inbox/ref-src.md").unwrap();
        assert_eq!(ref_before.outgoing_links.len(), 3);
        assert!(ref_before
            .outgoing_links
            .iter()
            .all(|l| l.target_path.as_deref() == Some("00-inbox/sub/sibling.md")));
        assert!(ref_before.tags.contains(&"real-tag".to_string()));
        assert!(!ref_before.tags.contains(&"fn-reference".to_string()));

        vault
            .move_note("00-inbox/ref-src.md", "10-projects/ref-src.md", true)
            .unwrap();
        let ref_after = vault.read_note("10-projects/ref-src.md").unwrap();
        assert!(ref_after.content.contains(r#"[r1]: ../00-inbox/sub/sibling.md "Sib""#));
        assert!(ref_after.content.contains("[r2]:../00-inbox/sub/sibling.md"));
        assert!(ref_after.content.contains("[r3]:\n  ../00-inbox/sub/sibling.md \"Multi\""));

        // Renaming a heading into an EXISTING earlier heading's name updates links to `#h-renamed-1` (NOT `#h-renamed`)!
        vault
            .create_note(
                "00-inbox/collide-head.md",
                "# Collide\n\nSee [go](#h-repeat).\n\n## Renamed\nFirst.\n\n## Repeat\nSecond.\n",
                None,
                false,
            )
            .unwrap();
        vault
            .rename_heading("00-inbox/collide-head.md", "Repeat", "Renamed", None, true, None)
            .unwrap();
        let col_after = vault.read_note("00-inbox/collide-head.md").unwrap();
        assert!(col_after.content.contains("[go](#h-renamed-1)"), "got: {}", col_after.content);

        // Renaming `## Repeat` ABOVE `## Renamed` shifts existing `#h-renamed` links UP to `#h-renamed-1`!
        vault
            .create_note(
                "00-inbox/collide-above.md",
                "# Collide Above\n\nSee [old](#h-repeat) and [orig](#h-renamed).\n\n## Repeat\nFirst.\n\n## Renamed\nSecond.\n",
                None,
                false,
            )
            .unwrap();
        vault
            .rename_heading("00-inbox/collide-above.md", "Repeat", "Renamed", None, true, None)
            .unwrap();
        let above_after = vault.read_note("00-inbox/collide-above.md").unwrap();
        assert!(above_after.content.contains("[old](#h-renamed)"), "got: {}", above_after.content);
        assert!(above_after.content.contains("[orig](#h-renamed-1)"), "got: {}", above_after.content);

        // Blockquoted code fences (`> ```markdown ... > ``` `) MUST NOT be indexed or rewritten on move!
        vault
            .create_note(
                "00-inbox/bq-fence.md",
                "# BQ Fence\n\n> ```markdown\n> [snippet]:sub/sibling.md\n> ```\n",
                None,
                false,
            )
            .unwrap();
        // List-item fenced code blocks & tricky CommonMark cases MUST match Comrak 100%:
        // 1. Standard `- ```markdown ... ``` `
        // 2. Unclosed list fence immediately followed by col-0 top-level fence
        // 3. 3-space list marker (`-   ```markdown`) exited by 2-space line
        // 4. 4-space indented closer inside top-level fence (does NOT close!)
        // 5. 5-space list marker (`-     ``` `) is indented code, NOT an opening fence!
        vault
            .create_note(
                "00-inbox/list-fence.md",
                concat!(
                    "# List Fence\n\n",
                    "- ```markdown\n  ## Example Heading\n  [example](sub/sibling.md)\n  ```\n",
                    "- [real](sub/sibling.md)\n\n",
                    "- ```markdown\n  [ex-unclosed](sub/sibling.md)\n```markdown\n[ex-top](sub/sibling.md)\n```\n",
                    "[real-after-top](sub/sibling.md)\n\n",
                    "-   ```markdown\n    [ex-3sp](sub/sibling.md)\n  [real-3sp](sub/sibling.md)\n\n",
                    "```markdown\n    ```\n## StillInFence\n```\n",
                    "-     ```\n",
                    "Paragraph line\n    # LooksLikeHeading\n\n",
                    "> ## QuotedReal\n> Inside quote.\n\n",
                    "## Real Heading\n",
                ),
                None,
                false,
            )
            .unwrap();
        let lf_before = vault.read_note("00-inbox/list-fence.md").unwrap();
        assert_eq!(lf_before.outgoing_links.len(), 3);
        assert!(lf_before.headings.iter().any(|h| h.text == "Real Heading"));
        assert!(lf_before.headings.iter().any(|h| h.text == "QuotedReal"));
        assert!(!lf_before.headings.iter().any(|h| h.text == "LooksLikeHeading"));
        assert!(!lf_before.headings.iter().any(|h| h.text == "Example Heading"));
        assert!(!lf_before.headings.iter().any(|h| h.text == "StillInFence"));

        // Container-bounded blockquote section read & edit + source-ordered footnote headings +
        // occurrence=0 rejection on missing heading + multiline Setext rename!
        vault
            .create_note(
                "00-inbox/container-sec.md",
                concat!(
                    "# Top\n\n",
                    "Ref second[^b] then first[^a].\n\n",
                    "> ## Quoted\n> Old quote body\n\n",
                    "Outside paragraph stays intact.\n\n",
                    "First line\nSecond line\n---\n\n",
                    "[^a]:\n    ## FnFirst\n    First fn body.\n\n",
                    "[^b]:\n    ## FnSecond\n    Second fn body.\n\n",
                    "## AfterFn\nFinal body.\n",
                ),
                None,
                false,
            )
            .unwrap();
        let cs = vault.read_note("00-inbox/container-sec.md").unwrap();
        // Headings MUST be in strictly ascending source-line order (FnFirst before FnSecond!)
        for w in cs.headings.windows(2) {
            assert!(w[0].file_line < w[1].file_line, "headings out of source order: {:?}", cs.headings);
        }
        // Reading Quoted section MUST NOT include Outside paragraph
        let quoted_sec = crate::parser::extract_section(
            "00-inbox/container-sec.md",
            &cs.content,
            "Quoted",
            true,
        )
        .unwrap();
        assert!(quoted_sec.contains("Old quote body"));
        assert!(!quoted_sec.contains("Outside paragraph stays intact."));
        // Editing Quoted section MUST keep replacement quoted AND preserve Outside paragraph
        let edited_cs = vault
            .edit_section_with_options(
                "00-inbox/container-sec.md",
                "Quoted",
                "New quote body",
                &EditSectionOptions {
                    mode: SectionEditMode::Replace,
                    include_subsections: false,
                    occurrence: None,
                    create_if_missing: false,
                },
                None,
            )
            .unwrap();
        assert!(edited_cs.content.contains("> ## Quoted\n> New quote body\n\nOutside paragraph stays intact."));
        // occurrence=0 MUST be rejected even with create_if_missing=true on a missing heading!
        assert!(
            vault
                .edit_section_with_options(
                    "00-inbox/container-sec.md",
                    "DoesNotExist",
                    "body",
                    &EditSectionOptions {
                        mode: SectionEditMode::Replace,
                        include_subsections: false,
                        occurrence: Some(0),
                        create_if_missing: true,
                    },
                    None,
                )
                .is_err()
        );
        // Renaming a multiline Setext heading replaces ALL heading text lines cleanly!
        let renamed_setext = vault
            .rename_heading(
                "00-inbox/container-sec.md",
                "First line Second line",
                "Renamed",
                None,
                false,
                None,
            )
            .unwrap();
        assert!(renamed_setext.note.headings.iter().any(|h| h.text == "Renamed"));
        assert!(!renamed_setext.note.headings.iter().any(|h| h.text.contains("Second line")));

        // Nested container edits (list item, footnote definition, two-level blockquote with inner quote,
        // and outer blockquote continuation) MUST keep replacements strictly inside their containers!
        vault
            .create_note(
                "00-inbox/nested-containers.md",
                concat!(
                    "# Nested\n\n",
                    "Ref[^1].\n\n",
                    "- ## ListHead\n  old list\n- sibling item\n\n",
                    "1. ## OrdHead\n   old ord\n2. ord next\n\n",
                    "- normal item\n-   [ ] task\n    ## PaddedTaskHead\n    old padded\n\n",
                    "> > ## Deep\n> > old deep\n>\n> outer tail\n\n",
                    "> - item\n>   ## QList\n>   old qlist\n\n",
                    "[^1]: ## FootHead\n    foot body\n\n",
                    "## Tail\ntail body\n",
                ),
                None,
                false,
            )
            .unwrap();
        // List-item fenced code block & nested bullets MUST preserve relative indentation!
        let after_list = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "ListHead",
                "```rust\nfn main() {\n    let b = 2;\n}\n```\n- nested sub\n  - deeper bullet\n\nsecond para",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(after_list.content.contains("  ```rust\n  fn main() {\n      let b = 2;\n  }\n  ```\n  - nested sub\n    - deeper bullet\n\n  second para\n- sibling item"));
        // Verbatim read_note(section="Parent") -> edit_section(replace, default include_subsections=false)
        // MUST NOT duplicate child subsections (`### Child`) — at top level, in footnotes, AND in wide ordered lists!
        let parent_note = vault
            .create_note(
                "00-inbox/parent-rt.md",
                concat!(
                    "# Doc\n\nRef[^f].\n\n",
                    "## Parent\nIntro\n\n### Child A\nBody A\n\n### Child B\nBody B\n\n",
                    "## Next\nAfter\n\n",
                    "> ## QPrepend\n>\n> Existing quoted\n\n",
                    "10. ## WideParent\n    Wide intro\n\n    ### WideChild\n    Wide child body\n\n",
                    "[^f]: ## FootParent\n    Foot intro\n\n    ### FootChild\n    Foot child body\n",
                ),
                None,
                false,
            )
            .unwrap();
        for sec_name in ["Parent", "WideParent", "FootParent"] {
            let sec_body = crate::parser::extract_section(
                "00-inbox/parent-rt.md",
                &parent_note.content,
                sec_name,
                true,
            )
            .unwrap();
            let (rt, changed) = vault
                .edit_section_with_options_and_status(
                    "00-inbox/parent-rt.md",
                    sec_name,
                    &sec_body,
                    &EditSectionOptions {
                        mode: SectionEditMode::Replace,
                        include_subsections: false,
                        occurrence: None,
                        create_if_missing: false,
                    },
                    None,
                )
                .unwrap();
            assert!(!changed, "verbatim round-trip changed {sec_name}");
            assert_eq!(rt.revision, parent_note.revision);
        }
        // Adding an unrelated deeper heading (`> ### Quoted` or `### Child C`) with `include_subsections=false`
        // MUST PRESERVE existing `### Child A` and `### Child B` (NEVER silently delete them!)
        let with_new_c = vault
            .edit_section(
                "00-inbox/parent-rt.md",
                "Parent",
                "Intro.\n\n> ### Quoted heading\n\n### Child C\nc",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(with_new_c.content.contains("### Child A\nBody A"));
        assert!(with_new_c.content.contains("### Child B\nBody B"));
        assert!(with_new_c.content.contains("### Child C"));
        // Partial existing child list (`### Child A` without `### Child B`) MUST be rejected safely!
        assert!(
            vault
                .edit_section(
                    "00-inbox/parent-rt.md",
                    "Parent",
                    "Intro.\n\n### Child A\nEdited A",
                    SectionEditMode::Replace,
                    false,
                    None,
                )
                .is_err()
        );
        // Same-level heading injection (`## Injected`) while children exist MUST be rejected safely!
        assert!(
            vault
                .edit_section(
                    "00-inbox/parent-rt.md",
                    "Parent",
                    "X\n\n## Injected\n\nY",
                    SectionEditMode::Replace,
                    false,
                    None,
                )
                .is_err()
        );
        // Round 19 structural integrity regression tests:
        // 1. Duplicate sibling child headings (`### A` twice): passing only ONE `### A` MUST be
        //    rejected with `include_subsections=false` (never silently deleting the second `### A`!).
        vault
            .create_note(
                "00-inbox/dup-children.md",
                "# Dup Children\n\n## Parent\n\nIntro\n\n### A\n\nfirst\n\n### A\n\nsecond\n\n## End\n\nDone.\n",
                None,
                false,
            )
            .unwrap();
        assert!(
            vault
                .edit_section(
                    "00-inbox/dup-children.md",
                    "Parent",
                    "Intro 2\n\n### A\n\nfirst 2\n",
                    SectionEditMode::Replace,
                    false,
                    None,
                )
                .is_err()
        );
        // 2. Moving a grandchild from `Child A` to `Child B` MUST be rejected with `include_subsections=false`!
        vault
            .create_note(
                "00-inbox/grandchild-move.md",
                "# Hierarchy\n\n## Parent\n\nIntro\n\n### Child A\n\n#### Grand\n\nG body\n\n### Child B\n\nB body\n",
                None,
                false,
            )
            .unwrap();
        assert!(
            vault
                .edit_section(
                    "00-inbox/grandchild-move.md",
                    "Parent",
                    "Intro\n\n### Child A\n\n### Child B\n\n#### Grand\n\nG moved\n",
                    SectionEditMode::Replace,
                    false,
                    None,
                )
                .is_err()
        );
        // 3. Deeper heading (`### NewChild`) above preserved `#### Deep` children MUST be rejected
        //    (never silently reparenting `#### Deep` under `### NewChild`!).
        vault
            .create_note(
                "00-inbox/deep-reparent.md",
                "# Deep\n\n## Parent\n\nIntro\n\n#### Deep 1\n\nD1\n\n#### Deep 2\n\nD2\n",
                None,
                false,
            )
            .unwrap();
        assert!(
            vault
                .edit_section(
                    "00-inbox/deep-reparent.md",
                    "Parent",
                    "Intro 2\n\n### NewChild\n\nNC body\n",
                    SectionEditMode::Replace,
                    false,
                    None,
                )
                .is_err()
        );
        // 4. Unclosed code fence in intro MUST be rejected so preserved children and sibling
        //    headings (`## End`) are NEVER swallowed from the parsed outline!
        assert!(
            vault
                .edit_section(
                    "00-inbox/dup-children.md",
                    "Parent",
                    "Intro\n\n```rust\nfn unclosed() {}",
                    SectionEditMode::Replace,
                    false,
                    None,
                )
                .is_err()
        );
        assert!(
            vault
                .edit_section_with_options(
                    "00-inbox/dup-children.md",
                    "Parent",
                    "Intro\n\n```rust\nfn unclosed() {}",
                    &crate::EditSectionOptions {
                        mode: SectionEditMode::Replace,
                        create_if_missing: false,
                        include_subsections: true,
                        occurrence: None,
                    },
                    None,
                )
                .is_err()
        );
        // 5. Leading blank line after heading inside 4-space footnotes, wide ordered lists, and
        //    blockquotes MUST be preserved on modified edits (while tight containers stay tight!).
        vault
            .create_note(
                "00-inbox/container-blank.md",
                "# Blank Lines\n\nRef[^f2].\n\n> ## QuoteBlank\n>\n> Quote intro.\n\n10. ## WideBlank\n\n    Wide intro.\n\n    ### WideBlankChild\n    Body.\n\n[^f2]: ## FootBlank\n\n    Foot intro.\n\n    ### FootBlankChild\n    Body.\n",
                None,
                false,
            )
            .unwrap();
        let foot_mod = vault
            .edit_section(
                "00-inbox/container-blank.md",
                "FootBlank",
                "Foot intro EDIT.",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(
            foot_mod
                .content
                .contains("[^f2]: ## FootBlank\n\n    Foot intro EDIT.\n"),
            "footnote edit dropped blank line: {}",
            foot_mod.content
        );
        let wide_mod = vault
            .edit_section(
                "00-inbox/container-blank.md",
                "WideBlank",
                "Wide intro EDIT.",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(
            wide_mod
                .content
                .contains("10. ## WideBlank\n\n    Wide intro EDIT.\n"),
            "wide list edit dropped blank line: {}",
            wide_mod.content
        );
        let quote_mod = vault
            .edit_section(
                "00-inbox/container-blank.md",
                "QuoteBlank",
                "Quote intro EDIT.",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(
            quote_mod
                .content
                .contains("> ## QuoteBlank\n>\n> Quote intro EDIT.\n"),
            "blockquote edit dropped blank line: {}",
            quote_mod.content
        );
        // Round 20 regressions:
        // 1. Moving a grandchild between two identically named sibling `### Child A` headings MUST be rejected!
        vault
            .create_note(
                "00-inbox/dup-sib-grand.md",
                "# Dup Siblings\n\n## Parent\n\nIntro\n\n### Child A\n\n#### Grand\n\nG1\n\n### Child A\n\nSecond A\n",
                None,
                false,
            )
            .unwrap();
        assert!(
            vault
                .edit_section(
                    "00-inbox/dup-sib-grand.md",
                    "Parent",
                    "Intro\n\n### Child A\n\nFirst A\n\n### Child A\n\n#### Grand\n\nMoved G1\n",
                    SectionEditMode::Replace,
                    false,
                    None,
                )
                .is_err()
        );
        // 2. `create_if_missing=true` on a note ending in an unclosed code fence MUST be rejected!
        vault
            .create_note(
                "00-inbox/unclosed-eof.md",
                "# Unclosed\n\n```rust\nfn oops() {}\n",
                None,
                false,
            )
            .unwrap();
        assert!(
            vault
                .edit_section(
                    "00-inbox/unclosed-eof.md",
                    "New Section",
                    "Body",
                    SectionEditMode::Replace,
                    true,
                    None,
                )
                .is_err()
        );
        // 3. Blockquote parent with a Setext child (`> QChild\n> ------`) MUST preserve trailing `>`
        //    so replacing intro succeeds and never merges into the Setext heading!
        vault
            .create_note(
                "00-inbox/quote-setext.md",
                "# QSetext\n\n> ## QParent\n>\n> body\n>\n> QChild\n> ------\n> child text\n",
                None,
                false,
            )
            .unwrap();
        let q_setext = vault
            .edit_section(
                "00-inbox/quote-setext.md",
                "QParent",
                "NEW BODY",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(
            q_setext
                .content
                .contains("> ## QParent\n>\n> NEW BODY\n>\n> QChild\n> ------\n"),
            "blockquote setext child corrupted: {}",
            q_setext.content
        );
        // 4. Prepend inside footnote, wide ordered list, and blockquote MUST preserve the leading blank line!
        let foot_prep = vault
            .edit_section(
                "00-inbox/container-blank.md",
                "FootBlank",
                "pre",
                SectionEditMode::Prepend,
                false,
                None,
            )
            .unwrap();
        assert!(
            foot_prep
                .content
                .contains("[^f2]: ## FootBlank\n\n    pre\n    Foot intro EDIT.\n"),
            "footnote prepend dropped blank line: {}",
            foot_prep.content
        );
        let wide_prep = vault
            .edit_section(
                "00-inbox/container-blank.md",
                "WideBlank",
                "pre",
                SectionEditMode::Prepend,
                false,
                None,
            )
            .unwrap();
        assert!(
            wide_prep
                .content
                .contains("10. ## WideBlank\n\n    pre\n    Wide intro EDIT.\n"),
            "wide list prepend dropped blank line: {}",
            wide_prep.content
        );
        // Replacing an indented list heading with `"## ListHead\nUnindented para\n- bullet"` MUST still
        // indent the unindented body after stripping the matching heading!
        let list_strip = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "ListHead",
                "## ListHead\nUnindented para\n- bullet",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(list_strip.content.contains("- ## ListHead\n  Unindented para\n  - bullet\n"));
        // Prepending `"Prepended.\n\n"` to a blockquote section starting with `>` preserves its
        // leading `>` blank line AND emits only ONE `>` between paragraphs (never `>\n>\n`)!
        let q_prep = vault
            .edit_section(
                "00-inbox/parent-rt.md",
                "QPrepend",
                "Prepended.\n\n",
                SectionEditMode::Prepend,
                false,
                None,
            )
            .unwrap();
        assert!(q_prep.content.contains("> ## QPrepend\n>\n> Prepended.\n>\n> Existing quoted"));
        assert!(!q_prep.content.contains(">\n>\n"));
        // Padded task-list item (`-   [ ] task`) MUST use 4 spaces (not parent list's 2 spaces!)
        let after_padded = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "PaddedTaskHead",
                "new padded body",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(after_padded.content.contains("    ## PaddedTaskHead\n    new padded body\n"));
        let padded_readback = crate::parser::extract_section(
            "00-inbox/nested-containers.md",
            &after_padded.content,
            "PaddedTaskHead",
            true,
        )
        .unwrap();
        assert!(padded_readback.contains("new padded body"));
        // Ordered list stays tight on append before `2. ord next`
        let after_ord = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "OrdHead",
                "appended ord",
                SectionEditMode::Append,
                false,
                None,
            )
            .unwrap();
        assert!(after_ord.content.contains("1. ## OrdHead\n   old ord\n   appended ord\n2. ord next"));
        let after_deep = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "Deep",
                "> cited line",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(after_deep.content.contains("> > ## Deep\n> > > cited line\n>\n> outer tail"));
        // Round-tripping verbatim `read_note(section="Deep").body` (with leading heading!) MUST NOT
        // duplicate `> > ## Deep`, MUST preserve revision, and MUST report `changed == false`!
        let deep_read = crate::parser::extract_section(
            "00-inbox/nested-containers.md",
            &after_deep.content,
            "Deep",
            true,
        )
        .unwrap();
        let (after_deep_verbatim, verbatim_changed) = vault
            .edit_section_with_options_and_status(
                "00-inbox/nested-containers.md",
                "Deep",
                &deep_read,
                &EditSectionOptions {
                    mode: SectionEditMode::Replace,
                    include_subsections: false,
                    occurrence: None,
                    create_if_missing: false,
                },
                None,
            )
            .unwrap();
        assert!(!verbatim_changed);
        assert_eq!(after_deep_verbatim.revision, after_deep.revision);
        assert_eq!(after_deep_verbatim.content.matches("> > ## Deep").count(), 1);
        // Mixed prefixed read-back + unprefixed agent line MUST prefix ONLY the unprefixed line!
        let after_deep_mixed = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "Deep",
                "> > > cited line\nadded by agent",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(after_deep_mixed.content.contains("> > ## Deep\n> > > cited line\n> > added by agent\n>\n> outer tail"));
        assert!(!after_deep_mixed.content.contains("> > > > >"));
        // Explicit leading blank line on Append creates a separate paragraph!
        let after_tail = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "Tail",
                "\n\nseparate paragraph",
                SectionEditMode::Append,
                false,
                None,
            )
            .unwrap();
        assert!(after_tail.content.contains("## Tail\ntail body\n\nseparate paragraph\n"));
        let after_qlist = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "QList",
                "- sub",
                SectionEditMode::Replace,
                false,
                None,
            )
            .unwrap();
        assert!(after_qlist.content.contains(">   ## QList\n>   - sub\n"));
        let after_foot = vault
            .edit_section(
                "00-inbox/nested-containers.md",
                "FootHead",
                "prepended foot line",
                SectionEditMode::Prepend,
                false,
                None,
            )
            .unwrap();
        assert!(after_foot.content.contains("[^1]: ## FootHead\n    prepended foot line\n    foot body"));
        let foot_readback = crate::parser::extract_section(
            "00-inbox/nested-containers.md",
            &after_foot.content,
            "FootHead",
            true,
        )
        .unwrap();
        assert!(foot_readback.contains("prepended foot line"));
        assert!(foot_readback.contains("foot body"));

        let bq_before = vault.read_note("00-inbox/bq-fence.md").unwrap();
        assert!(bq_before.outgoing_links.is_empty());
        vault
            .move_note("00-inbox/sub/sibling.md", "00-inbox/sub/sibling-renamed.md", true)
            .unwrap();
        let bq_after = vault.read_note("00-inbox/bq-fence.md").unwrap();
        assert!(bq_after.content.contains("> [snippet]:sub/sibling.md"));
        let lf_after = vault.read_note("00-inbox/list-fence.md").unwrap();
        assert!(lf_after.content.contains("  [example](sub/sibling.md)"));
        assert!(lf_after.content.contains("  [ex-unclosed](sub/sibling.md)"));
        assert!(lf_after.content.contains("[ex-top](sub/sibling.md)"));
        assert!(lf_after.content.contains("    [ex-3sp](sub/sibling.md)"));
        assert!(lf_after.content.contains("- [real](sub/sibling-renamed.md)"));
        assert!(lf_after.content.contains("[real-after-top](sub/sibling-renamed.md)"));
        assert!(lf_after.content.contains("  [real-3sp](sub/sibling-renamed.md)"));
    }

    #[test]
    fn rejects_absolute_paths_traversal_and_invalid_frontmatter() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        assert!(normalize_note_path("/etc/passwd.md").is_err());
        assert!(normalize_note_path("../outside.md").is_err());
        assert!(normalize_note_path(".bitop/config.toml").is_err());

        let bad_fm = "---\ntitle: [unclosed\n---\n# Bad\n";
        let err = vault.create_note("00-inbox/bad.md", bad_fm, None, false).unwrap_err();
        assert!(matches!(err, VaultError::InvalidFrontmatter(_)));
    }

    #[test]
    fn rapid_same_second_trash_never_clobbers_and_purge_works() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        vault.create_note("00-inbox/dup.md", "# Copy 1\n", None, false).unwrap();
        let d1 = vault.delete_note("00-inbox/dup.md", false).unwrap();
        vault.create_note("00-inbox/dup.md", "# Copy 2\n", None, false).unwrap();
        let d2 = vault.delete_note("00-inbox/dup.md", false).unwrap();

        assert_ne!(d1.trash_path, d2.trash_path);
        let trash = vault.list_trash().unwrap();
        assert_eq!(trash.len(), 2);

        let r1 = vault.restore_trash(d1.trash_path.as_deref().unwrap()).unwrap();
        let r2 = vault.restore_trash(d2.trash_path.as_deref().unwrap()).unwrap();
        assert_ne!(r1.path, r2.path);
        assert!(r1.content.contains("Copy 1"));
        assert!(r2.content.contains("Copy 2"));
    }

    #[test]
    fn filtered_search_applies_filters_before_limit_and_operators_work() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        for i in 0..10 {
            vault
                .create_note(
                    &format!("30-resources/other-{i}.md"),
                    "# Noise\n\nkubernetes kubernetes kubernetes cluster\n",
                    None,
                    false,
                )
                .unwrap();
        }
        vault
            .create_note(
                "10-projects/target.md",
                "---\ntags: [prod]\n---\n# Target\n\nSingle mention of kubernetes.\n",
                None,
                false,
            )
            .unwrap();

        // With limit=1 and folder filter, target MUST be found even though 10 higher-scoring notes exist outside the folder!
        let hits = vault
            .search_notes("kubernetes", Some("10-projects"), Some("prod"), 1)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "10-projects/target.md");

        // Inline operators + exclusion without positive terms
        let op_hits = vault
            .search_notes("path:10-projects tag:prod kubernetes", None, None, 10)
            .unwrap();
        assert_eq!(op_hits.len(), 1);
        assert_eq!(op_hits[0].path, "10-projects/target.md");

        let excl_hits = vault
            .search_notes("tag:prod -kubernetes", None, None, 10)
            .unwrap();
        assert_eq!(excl_hits.len(), 0);

        let bare_excl = vault.search_notes("-kubernetes", None, None, 20).unwrap();
        assert_eq!(bare_excl.len(), 0);

        // Idempotent byte-identical update_note does not raise a false conflict
        let target = vault.read_note("10-projects/target.md").unwrap();
        let replay = vault
            .update_note("10-projects/target.md", &target.content, Some("stale-rev"))
            .unwrap();
        assert_eq!(replay.revision, target.revision);
    }

    #[test]
    fn replace_text_rename_heading_and_frontmatter_key_order_work() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        let note = vault
            .create_note(
                "10-projects/doc.md",
                "---\nz_last: 1\na_first: 2\n---\n# Doc\n\n## Old Section\nHello world.\n",
                None,
                false,
            )
            .unwrap();

        let mut set = Map::new();
        set.insert("m_middle".into(), Value::String("ok".into()));
        let fm_updated = vault
            .update_frontmatter("10-projects/doc.md", &set, &[], Some(&note.revision))
            .unwrap();
        let z_pos = fm_updated.content.find("z_last").unwrap();
        let a_pos = fm_updated.content.find("a_first").unwrap();
        assert!(z_pos < a_pos, "frontmatter key order should be preserved");

        let rep = vault
            .replace_text(
                "10-projects/doc.md",
                "Hello world.",
                "Hello Rust.",
                Some(1),
                Some(&fm_updated.revision),
            )
            .unwrap();
        assert_eq!(rep.replacements, 1);
        assert!(rep.note.content.contains("Hello Rust."));

        vault
            .create_note(
                "20-areas/ref.md",
                "# Ref\n\nSee [[doc#Old Section]].\n",
                None,
                false,
            )
            .unwrap();
        let renamed = vault
            .rename_heading(
                "10-projects/doc.md",
                "Old Section",
                "New Section",
                None,
                true,
                Some(&rep.note.revision),
            )
            .unwrap();
        assert_eq!(renamed.links_rewritten, 1);
        assert!(renamed.note.content.contains("## New Section"));
        let ref_after = vault.read_note("20-areas/ref.md").unwrap();
        assert!(ref_after.content.contains("[[doc#New Section]]"));
    }

    #[test]
    fn capture_inbox_and_daily_note_work() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        let captured = vault
            .capture_inbox("Idea", "Build a GPUI desktop app", &["gpui".into()], Some("agent"))
            .unwrap();
        assert!(captured.path.starts_with("00-inbox/"));
        assert!(captured.tags.contains(&"inbox".to_string()));
        assert!(captured.tags.contains(&"gpui".to_string()));

        let (daily1, created1) = vault
            .daily_note_with_status(Some("2026-12-08"), None, Some("- First item"))
            .unwrap();
        assert!(created1);
        assert_eq!(daily1.path, "daily/2026-12-08.md");
        assert!(daily1.content.contains("- First item"));

        let (daily2, created2) = vault
            .daily_note_with_status(Some("2026-12-08"), None, Some("- Second item"))
            .unwrap();
        assert!(!created2);
        assert!(daily2.content.contains("- First item"));
        assert!(daily2.content.contains("- Second item"));

        // People bucket is auto-scaffolded, classified, filterable, and archivable.
        assert!(dir.path().join("people").is_dir());
        let person = vault
            .create_note(
                "people/alice-smith.md",
                "---\nrole: Staff Engineer\ntags:\n  - people\n---\n\n# Alice Smith\n\n## 1:1 Notes\n- Great pairing session.\n",
                None,
                false,
            )
            .unwrap();
        assert_eq!(
            vault.config().para.classify_path(&person.path),
            Some(crate::ParaCategory::People)
        );
        let people_notes = vault
            .list_notes(&ListNotesFilter {
                category: Some(crate::ParaCategory::People),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(people_notes.len(), 1);
        assert_eq!(people_notes[0].title, "Alice Smith");
    }

    #[test]
    fn section_edit_create_empty_containers_and_repeated_blockquote_prepends() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        // 1. `create_if_missing` MUST NOT report false success when `new_content` closes an
        //    unclosed code fence (or HTML comment) and adds an unrelated `## Other` heading!
        vault
            .create_note("00-inbox/open-fence.md", "# Open\n\n```rust\nfn x() {}\n", None, false)
            .unwrap();
        assert!(
            vault
                .edit_section(
                    "00-inbox/open-fence.md",
                    "Missing",
                    "```\n\n## Other\n\nhi",
                    SectionEditMode::Replace,
                    true,
                    None,
                )
                .is_err()
        );
        vault
            .create_note("00-inbox/open-comment.md", "# Open\n\n<!-- unclosed\n", None, false)
            .unwrap();
        assert!(
            vault
                .edit_section(
                    "00-inbox/open-comment.md",
                    "Missing",
                    "-->\n\n## Other\n\nhi",
                    SectionEditMode::Replace,
                    true,
                    None,
                )
                .is_err()
        );

        // 2. Hierarchical `create_if_missing` (`Root > Missing` under `## Root`) creates a child
        //    `### Missing` under `## Root` so reading `Root > Missing` immediately succeeds!
        vault
            .create_note("00-inbox/hier-create.md", "# Doc\n\n## Root\n\nRoot intro.\n\n## After\n\nEnd.\n", None, false)
            .unwrap();
        let hc = vault
            .edit_section(
                "00-inbox/hier-create.md",
                "Root > Missing",
                "Child body.",
                SectionEditMode::Replace,
                true,
                None,
            )
            .unwrap();
        assert!(hc.content.contains("### Missing\n\nChild body.\n"));
        let read_child = crate::parser::extract_section(
            "00-inbox/hier-create.md",
            &hc.content,
            "Root > Missing",
            true,
        )
        .unwrap();
        assert!(read_child.contains("Child body."));

        // 3. Frontmatter-only note `create_if_missing` adds a tidy blank line after closing `---`.
        vault
            .create_note("00-inbox/fm-only.md", "---\ntitle: FM Only\n---\n", None, false)
            .unwrap();
        let fm_created = vault
            .edit_section(
                "00-inbox/fm-only.md",
                "Fresh",
                "Hello.",
                SectionEditMode::Replace,
                true,
                None,
            )
            .unwrap();
        assert!(
            fm_created.content.contains("---\n\n## Fresh\n\nHello.\n"),
            "missing blank line after frontmatter: {}",
            fm_created.content
        );

        // 4. Empty wide-list (`10. ## Wide\n\n`) and referenced footnote (`[^f]: ## Foot\n\n`)
        //    preserve their leading blank line across Replace, Prepend, and Append!
        for mode in [SectionEditMode::Replace, SectionEditMode::Prepend, SectionEditMode::Append] {
            let p = format!("00-inbox/empty-{mode:?}.md");
            vault
                .create_note(
                    &p,
                    "# Empty\n\nRef[^f].\n\n10. ## Wide\n\n[^f]: ## Foot\n\n",
                    None,
                    false,
                )
                .unwrap();
            let w = vault
                .edit_section(&p, "Wide", "New", mode, false, None)
                .unwrap();
            assert!(
                w.content.contains("10. ## Wide\n\n    New\n"),
                "empty wide {mode:?} dropped blank line: {}",
                w.content
            );
            let f = vault
                .edit_section(&p, "Foot", "New", mode, false, None)
                .unwrap();
            assert!(
                f.content.contains("[^f]: ## Foot\n\n    New\n"),
                "empty foot {mode:?} dropped blank line: {}",
                f.content
            );
        }

        // 5. Repeated `Prepend` on a blockquote parent before a Setext child MUST NOT pile up `>` lines,
        //    and clearing the quoted parent with `""` preserves the blank `>` separator!
        vault
            .create_note(
                "00-inbox/q-repeat.md",
                "# QR\n\n> ## QParent\n>\n> body\n>\n> QChild\n> ------\n> child\n",
                None,
                false,
            )
            .unwrap();
        let p1 = vault
            .edit_section("00-inbox/q-repeat.md", "QParent", "p1", SectionEditMode::Prepend, false, None)
            .unwrap();
        assert!(
            p1.content.contains("> ## QParent\n>\n> p1\n> body\n>\n> QChild\n> ------\n"),
            "prepend 1 bad: {}",
            p1.content
        );
        let p2 = vault
            .edit_section("00-inbox/q-repeat.md", "QParent", "p2", SectionEditMode::Prepend, false, None)
            .unwrap();
        assert!(
            p2.content.contains("> ## QParent\n>\n> p2\n> p1\n> body\n>\n> QChild\n> ------\n"),
            "prepend 2 piled up `>`: {}",
            p2.content
        );
        assert!(!p2.content.contains(">\n>\n"));
        let cleared = vault
            .edit_section("00-inbox/q-repeat.md", "QParent", "", SectionEditMode::Replace, false, None)
            .unwrap();
        assert!(
            cleared.content.contains("> ## QParent\n>\n> QChild\n> ------\n"),
            "clearing quoted parent dropped separator: {}",
            cleared.content
        );

        // 6. Round 22 regressions:
        //    - `create_if_missing` with `occurrence > 1` MUST be rejected!
        let occ_err = vault
            .edit_section_with_options(
                "00-inbox/hier-create.md",
                "Root > SecondMissing",
                "Body",
                &crate::EditSectionOptions {
                    mode: SectionEditMode::Replace,
                    create_if_missing: true,
                    include_subsections: false,
                    occurrence: Some(2),
                },
                None,
            )
            .unwrap_err();
        assert!(occ_err.to_string().contains("occurrence 2"));

        //    - Creating a child under level-6 `###### Parent` returns a clear max-depth error (not "open block")!
        vault
            .create_note("00-inbox/h6-parent.md", "###### DeepParent\n\nBody.\n", None, false)
            .unwrap();
        let h6_err = vault
            .edit_section(
                "00-inbox/h6-parent.md",
                "DeepParent > Child",
                "Body",
                SectionEditMode::Replace,
                true,
                None,
            )
            .unwrap_err();
        assert!(h6_err.to_string().contains("maximum depth of 6"));

        //    - Creating a child whose supplied content introduces a second matching child heading
        //      returns a clear ambiguity error (not "open block")!
        let dup_err = vault
            .edit_section(
                "00-inbox/hier-create.md",
                "Root > DupChild",
                "First\n\n### DupChild\n\nSecond",
                SectionEditMode::Replace,
                true,
                None,
            )
            .unwrap_err();
        assert!(dup_err.to_string().contains("ambiguous"));
    }

    #[test]
    fn section_edit_round23_path_and_fence_guards() {
        let dir = TempDir::new().unwrap();
        let vault = Vault::open(dir.path()).unwrap();

        // 1. Trailing/leading/empty `>` path segments MUST be rejected (never matching the parent!).
        vault
            .create_note(
                "00-inbox/empty-seg.md",
                "# Doc\n\n## Parent\n\nIMPORTANT parent body\n",
                None,
                false,
            )
            .unwrap();
        for bad_q in ["Parent > ", "Parent >   ", " > Parent", "Parent > > Child"] {
            assert!(
                vault
                    .edit_section("00-inbox/empty-seg.md", bad_q, "overwrite", SectionEditMode::Replace, true, None)
                    .is_err(),
                "expected error for empty segment query '{bad_q}'"
            );
            assert!(
                vault
                    .edit_section("00-inbox/empty-seg.md", bad_q, "overwrite", SectionEditMode::Replace, false, None)
                    .is_err(),
                "expected error for empty segment query '{bad_q}' (no create)"
            );
        }
        let untouched = vault.read_note("00-inbox/empty-seg.md").unwrap();
        assert!(untouched.content.contains("IMPORTANT parent body"));

        // 2. Creating a child section (`Root > Broken`) whose body leaves an unclosed code fence
        //    immediately before `## Sibling` MUST be rejected so `## Sibling` stays intact!
        vault
            .create_note(
                "00-inbox/sibling-guard.md",
                "# Doc\n\n## Root\n\nRoot intro.\n\n## Sibling\n\nSibling body.\n",
                None,
                false,
            )
            .unwrap();
        assert!(
            vault
                .edit_section(
                    "00-inbox/sibling-guard.md",
                    "Root > Broken",
                    "```rust\nfn unclosed() {}",
                    SectionEditMode::Replace,
                    true,
                    None,
                )
                .is_err()
        );
        let sib = crate::parser::extract_section(
            "00-inbox/sibling-guard.md",
            &vault.read_note("00-inbox/sibling-guard.md").unwrap().content,
            "Sibling",
            true,
        )
        .unwrap();
        assert!(sib.contains("Sibling body."));

        // 3. `occurrence: Some(1)` MUST NOT bypass duplicate-heading ambiguity rejection during creation!
        let occ1_dup = vault
            .edit_section_with_options(
                "00-inbox/sibling-guard.md",
                "Root > DupOne",
                "First\n\n### DupOne\n\nSecond",
                &crate::EditSectionOptions {
                    mode: SectionEditMode::Replace,
                    create_if_missing: true,
                    include_subsections: false,
                    occurrence: Some(1),
                },
                None,
            )
            .unwrap_err();
        assert!(occ1_dup.to_string().contains("ambiguous"));
    }
}
