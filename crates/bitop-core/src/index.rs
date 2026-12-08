use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value};

use crate::error::VaultResult;
use crate::model::{
    ActivityEntry, ActivityFilter, Backlink, GraphEdge, GraphNeighbors, GraphNode, Heading,
    ListNotesFilter, NoteLink, NoteSummary, SearchHit, TagCount, VaultGraph, VaultGraphNode,
    VaultStats, unix_to_iso,
};
use crate::parser::{
    ParsedNote, build_canonical_target_map, build_exact_path_map, normalize_tag,
    resolve_wikilink_target,
};

pub struct PhraseCandidate {
    pub path: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
}

pub struct IndexedNoteInput<'a> {
    pub path: &'a str,
    pub revision: &'a str,
    pub modified_at: i64,
    pub size_bytes: u64,
    pub parsed: &'a ParsedNote,
}

pub struct VaultIndex {
    conn: Mutex<Connection>,
}

impl VaultIndex {
    pub fn open(db_path: &Path) -> VaultResult<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS notes (
                path TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                revision TEXT NOT NULL,
                frontmatter_json TEXT NOT NULL,
                modified_at INTEGER NOT NULL,
                size_bytes INTEGER NOT NULL,
                body TEXT NOT NULL,
                aliases_json TEXT NOT NULL DEFAULT '[]',
                starred INTEGER NOT NULL DEFAULT 0
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
                path UNINDEXED,
                title,
                tags,
                body,
                tokenize = 'porter unicode61'
            );

            CREATE TABLE IF NOT EXISTS tags (
                note_path TEXT NOT NULL REFERENCES notes(path) ON DELETE CASCADE,
                tag TEXT NOT NULL,
                PRIMARY KEY (note_path, tag)
            );
            CREATE INDEX IF NOT EXISTS idx_tags_tag ON tags(tag);

            CREATE TABLE IF NOT EXISTS links (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                source_path TEXT NOT NULL REFERENCES notes(path) ON DELETE CASCADE,
                target_raw TEXT NOT NULL,
                target_path TEXT,
                alias TEXT,
                heading TEXT,
                link_kind TEXT NOT NULL DEFAULT 'wikilink'
            );
            CREATE INDEX IF NOT EXISTS idx_links_source ON links(source_path);
            CREATE INDEX IF NOT EXISTS idx_links_target ON links(target_path);

            CREATE TABLE IF NOT EXISTS headings (
                note_path TEXT NOT NULL REFERENCES notes(path) ON DELETE CASCADE,
                level INTEGER NOT NULL,
                text TEXT NOT NULL,
                line INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_headings_note ON headings(note_path);

            CREATE TABLE IF NOT EXISTS activity (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp INTEGER NOT NULL,
                actor TEXT NOT NULL,
                action TEXT NOT NULL,
                path TEXT,
                summary TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_activity_ts ON activity(timestamp DESC, id DESC);
            "#,
        )?;

        // Idempotent schema migrations for existing `.bitop/index.db` files.
        let _ = conn.execute(
            "ALTER TABLE notes ADD COLUMN aliases_json TEXT NOT NULL DEFAULT '[]'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE notes ADD COLUMN starred INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE links ADD COLUMN link_kind TEXT NOT NULL DEFAULT 'wikilink'",
            [],
        );

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn existing_revisions(&self) -> VaultResult<HashMap<String, String>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare("SELECT path, revision FROM notes")?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for row in rows {
            let (p, r) = row?;
            map.insert(p, r);
        }
        Ok(map)
    }

    pub fn upsert_note(&self, input: &IndexedNoteInput<'_>) -> VaultResult<()> {
        let mut conn = self.conn.lock().expect("sqlite lock poisoned");
        let tx = conn.transaction()?;

        upsert_note_in_tx(&tx, input)?;
        resolve_all_links_in_tx(&tx)?;

        tx.commit()?;
        Ok(())
    }

    pub fn upsert_batch(&self, inputs: &[IndexedNoteInput<'_>], removed_paths: &[String]) -> VaultResult<()> {
        let mut conn = self.conn.lock().expect("sqlite lock poisoned");
        let tx = conn.transaction()?;

        for path in removed_paths {
            delete_note_in_tx(&tx, path)?;
        }
        for input in inputs {
            upsert_note_in_tx(&tx, input)?;
        }
        resolve_all_links_in_tx(&tx)?;

        tx.commit()?;
        Ok(())
    }

    pub fn remove_note(&self, path: &str) -> VaultResult<()> {
        let mut conn = self.conn.lock().expect("sqlite lock poisoned");
        let tx = conn.transaction()?;
        delete_note_in_tx(&tx, path)?;
        resolve_all_links_in_tx(&tx)?;
        tx.commit()?;
        Ok(())
    }

    fn query_matching_notes(&self, filter: &ListNotesFilter) -> VaultResult<Vec<NoteSummary>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT path, title, revision, frontmatter_json, modified_at, size_bytes, aliases_json, starred
             FROM notes
             ORDER BY modified_at DESC, path ASC",
        )?;

        let normalized_folder = filter.folder.as_deref().map(|f| {
            let trimmed = f.trim().trim_matches('/');
            if trimmed.is_empty() {
                String::new()
            } else {
                format!("{trimmed}/")
            }
        });
        let normalized_tag = filter.tag.as_deref().map(normalize_tag);

        let all_tags = load_all_tags_map(&conn)?;

        let rows = stmt.query_map([], |row| {
            let path: String = row.get(0)?;
            let title: String = row.get(1)?;
            let revision: String = row.get(2)?;
            let fm_json: String = row.get(3)?;
            let modified_at: i64 = row.get(4)?;
            let size_bytes: i64 = row.get(5)?;
            let aliases_json: String = row.get(6)?;
            let starred: i64 = row.get(7)?;
            Ok((
                path,
                title,
                revision,
                fm_json,
                modified_at,
                size_bytes as u64,
                aliases_json,
                starred != 0,
            ))
        })?;

        let mut results = Vec::new();
        for row in rows {
            let (path, title, revision, fm_json, modified_at, size_bytes, aliases_json, starred) =
                row?;

            if let Some(ref prefix) = normalized_folder
                && !prefix.is_empty()
                && !path.starts_with(prefix)
            {
                continue;
            }

            let tags = all_tags.get(&path).cloned().unwrap_or_default();
            if let Some(ref wanted_tag) = normalized_tag {
                let matched = tags.iter().any(|t| {
                    t == wanted_tag || t.starts_with(&format!("{wanted_tag}/"))
                });
                if !matched {
                    continue;
                }
            }

            let frontmatter: Map<String, Value> =
                serde_json::from_str(&fm_json).unwrap_or_default();

            if let Some(ref key) = filter.frontmatter_key {
                let Some(val) = frontmatter.get(key) else {
                    continue;
                };
                if let Some(ref expected) = filter.frontmatter_value
                    && !frontmatter_value_matches(val, expected)
                {
                    continue;
                }
            }

            let aliases: Vec<String> = serde_json::from_str(&aliases_json).unwrap_or_default();

            results.push(NoteSummary {
                path,
                title,
                revision,
                tags,
                aliases,
                starred,
                frontmatter,
                modified_at,
                modified_at_iso: unix_to_iso(modified_at),
                size_bytes,
            });
        }

        Ok(results)
    }

    pub fn list_notes(&self, filter: &ListNotesFilter) -> VaultResult<Vec<NoteSummary>> {
        let results = self.query_matching_notes(filter)?;
        let offset = filter.offset.unwrap_or(0);
        let limit = filter.limit.unwrap_or(200).min(1000);
        Ok(results.into_iter().skip(offset).take(limit).collect())
    }

    /// List notes matching `filter` along with the true uncapped total count BEFORE pagination.
    pub fn list_notes_paged(&self, filter: &ListNotesFilter) -> VaultResult<(Vec<NoteSummary>, usize)> {
        let all = self.query_matching_notes(filter)?;
        let total = all.len();
        let offset = filter.offset.unwrap_or(0);
        let limit = filter.limit.unwrap_or(100).clamp(1, 1000);
        let page = all.into_iter().skip(offset).take(limit).collect();
        Ok((page, total))
    }

    /// Return all notes in the vault without the 1,000-row API pagination cap (for explorer/folder counts).
    pub fn list_all_notes_unbounded(&self) -> VaultResult<Vec<NoteSummary>> {
        self.query_matching_notes(&ListNotesFilter::default())
    }

    /// Full-text search supporting `"exact phrase"`, `OR`, `-exclude`, `tag:foo`, `path:dir` operators.
    /// All folder, path, and tag filters are pushed into SQLite BEFORE BM25 ranking & LIMIT so
    /// matching notes can never be truncated away by higher-ranking unrelated results.
    pub fn search_notes(
        &self,
        query: &str,
        folder: Option<&str>,
        tag: Option<&str>,
        limit: usize,
    ) -> VaultResult<Vec<SearchHit>> {
        let parsed_q = parse_search_query(query, folder, tag);
        let capped_limit = limit.clamp(1, 200) as i64;

        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let all_tags = load_all_tags_map(&conn)?;

        // Operator/exclusion-only search (e.g. `tag:rust -draft` or `-needle` without positive FTS terms)
        let Some(fts_query) = parsed_q.fts_expr else {
            if parsed_q.folder_prefixes.is_empty()
                && parsed_q.required_tags.is_empty()
                && parsed_q.excluded_fts_terms.is_empty()
            {
                return Ok(Vec::new());
            }
            return search_metadata_only(
                &conn,
                &all_tags,
                &parsed_q.folder_prefixes,
                &parsed_q.required_tags,
                &parsed_q.excluded_fts_terms,
                capped_limit,
            );
        };

        let mut sql = String::from(
            "SELECT f.path, n.title, snippet(notes_fts, 3, '«', '»', '…', 24), bm25(notes_fts, 0.0, 5.0, 3.0, 1.0) AS rank
             FROM notes_fts f
             JOIN notes n ON n.path = f.path
             WHERE notes_fts MATCH ?1",
        );

        let mut bind_strings: Vec<String> = vec![fts_query];

        for prefix in &parsed_q.folder_prefixes {
            let p_idx = bind_strings.len() + 1;
            sql.push_str(&format!(" AND (n.path LIKE ?{p_idx} ESCAPE '\\')"));
            bind_strings.push(format!("{}%", escape_like(prefix)));
        }

        for req_tag in &parsed_q.required_tags {
            let exact_idx = bind_strings.len() + 1;
            let nested_idx = bind_strings.len() + 2;
            sql.push_str(&format!(
                " AND EXISTS (SELECT 1 FROM tags t WHERE t.note_path = n.path AND (t.tag = ?{exact_idx} OR t.tag LIKE ?{nested_idx} ESCAPE '\\'))"
            ));
            bind_strings.push(req_tag.clone());
            bind_strings.push(format!("{}/%", escape_like(req_tag)));
        }

        let limit_idx = bind_strings.len() + 1;
        sql.push_str(&format!(" ORDER BY rank ASC LIMIT ?{limit_idx}"));

        let mut stmt = conn.prepare(&sql)?;
        let mut param_refs: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(bind_strings.len() + 1);
        for s in &bind_strings {
            param_refs.push(s);
        }
        param_refs.push(&capped_limit);

        let rows = match stmt.query_map(param_refs.as_slice(), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
            ))
        }) {
            Ok(r) => r,
            Err(_) => return Ok(Vec::new()),
        };

        let mut hits = Vec::new();
        for row in rows {
            let (path, title, snippet, rank) = row?;
            let tags = all_tags.get(&path).cloned().unwrap_or_default();
            hits.push(SearchHit {
                path,
                title,
                snippet,
                tags,
                score: -rank,
            });
        }
        Ok(hits)
    }

    /// Return candidate notes (path, title, body, tags) matching any exact phrase in `phrases` via FTS5.
    /// Used by `find_unlinked_mentions` before exact whole-word prose verification.
    pub fn find_phrase_candidates(
        &self,
        phrases: &[String],
        exclude_path: &str,
        limit: usize,
    ) -> VaultResult<Vec<PhraseCandidate>> {
        let valid: Vec<String> = phrases
            .iter()
            .map(|p| p.trim().to_string())
            .filter(|p| p.len() >= 3)
            .collect();
        if valid.is_empty() {
            return Ok(Vec::new());
        }

        let fts_or = valid
            .iter()
            .map(|p| format!("\"{}\"", p.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR ");

        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let all_tags = load_all_tags_map(&conn)?;
        let capped = limit.clamp(1, 200) as i64;

        let mut stmt = conn.prepare(
            "SELECT n.path, n.title, n.body
             FROM notes_fts f
             JOIN notes n ON n.path = f.path
             WHERE notes_fts MATCH ?1 AND n.path != ?2
             ORDER BY bm25(notes_fts, 0.0, 2.0, 1.0, 5.0) ASC
             LIMIT ?3",
        )?;

        let rows = match stmt.query_map(params![fts_or, exclude_path, capped], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            Ok(r) => r,
            Err(_) => return Ok(Vec::new()),
        };

        let mut out = Vec::new();
        for row in rows {
            let (path, title, body) = row?;
            let tags = all_tags.get(&path).cloned().unwrap_or_default();
            out.push(PhraseCandidate {
                path,
                title,
                body,
                tags,
            });
        }
        Ok(out)
    }

    pub fn get_outgoing_links(&self, path: &str) -> VaultResult<Vec<NoteLink>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT target_raw, target_path, alias, heading, link_kind
             FROM links
             WHERE source_path = ?1
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![path], |row| {
            let kind: String = row.get(4)?;
            Ok(NoteLink {
                target_raw: row.get(0)?,
                target_path: row.get(1)?,
                alias: row.get(2)?,
                heading: row.get(3)?,
                is_markdown: kind == "markdown",
            })
        })?;
        let mut links = Vec::new();
        for row in rows {
            links.push(row?);
        }
        Ok(links)
    }

    pub fn get_backlinks(&self, path: &str) -> VaultResult<Vec<Backlink>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT DISTINCT l.source_path, n.title, l.alias, l.heading
             FROM links l
             JOIN notes n ON n.path = l.source_path
             WHERE l.target_path = ?1
             ORDER BY l.source_path ASC",
        )?;
        let rows = stmt.query_map(params![path], |row| {
            Ok(Backlink {
                source_path: row.get(0)?,
                source_title: row.get(1)?,
                alias: row.get(2)?,
                heading: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_headings(&self, path: &str) -> VaultResult<Vec<Heading>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT level, text, line FROM headings WHERE note_path = ?1 ORDER BY line ASC",
        )?;
        let rows = stmt.query_map(params![path], |row| {
            let line = row.get::<_, i64>(2)? as usize;
            let text: String = row.get(1)?;
            Ok(Heading {
                level: row.get::<_, i64>(0)? as u8,
                heading_path: text.clone(),
                text,
                line,
                file_line: line,
                body_line: line,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_graph_neighbors(&self, root_path: &str, max_depth: usize) -> VaultResult<GraphNeighbors> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let depth_limit = max_depth.clamp(1, 3);

        let mut titles: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT path, title FROM notes")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for r in rows {
                let (p, t) = r?;
                titles.insert(p, t);
            }
        }

        let mut all_edges: Vec<GraphEdge> = Vec::new();
        {
            let mut stmt = conn.prepare(
                "SELECT source_path, target_path, alias, heading FROM links WHERE target_path IS NOT NULL",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(GraphEdge {
                    source: r.get(0)?,
                    target: r.get(1)?,
                    alias: r.get(2)?,
                    heading: r.get(3)?,
                })
            })?;
            for r in rows {
                all_edges.push(r?);
            }
        }

        let mut visited: BTreeMap<String, usize> = BTreeMap::new();
        let mut queue = VecDeque::new();
        visited.insert(root_path.to_string(), 0);
        queue.push_back((root_path.to_string(), 0usize));

        while let Some((curr, depth)) = queue.pop_front() {
            if depth >= depth_limit {
                continue;
            }
            for edge in &all_edges {
                if edge.source == curr && !visited.contains_key(&edge.target) {
                    visited.insert(edge.target.clone(), depth + 1);
                    queue.push_back((edge.target.clone(), depth + 1));
                } else if edge.target == curr && !visited.contains_key(&edge.source) {
                    visited.insert(edge.source.clone(), depth + 1);
                    queue.push_back((edge.source.clone(), depth + 1));
                }
            }
        }

        let nodes: Vec<GraphNode> = visited
            .iter()
            .map(|(path, &depth)| GraphNode {
                path: path.clone(),
                title: titles.get(path).cloned().unwrap_or_else(|| path.clone()),
                depth,
            })
            .collect();

        let node_set: HashSet<&String> = visited.keys().collect();
        let edges: Vec<GraphEdge> = all_edges
            .into_iter()
            .filter(|e| node_set.contains(&e.source) && node_set.contains(&e.target))
            .collect();

        Ok(GraphNeighbors {
            root: root_path.to_string(),
            nodes,
            edges,
        })
    }

    pub fn full_vault_graph(&self) -> VaultResult<VaultGraph> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");

        let mut edges: Vec<GraphEdge> = Vec::new();
        let mut degree_map: HashMap<String, usize> = HashMap::new();
        {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT source_path, target_path, alias, heading FROM links WHERE target_path IS NOT NULL",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(GraphEdge {
                    source: r.get(0)?,
                    target: r.get(1)?,
                    alias: r.get(2)?,
                    heading: r.get(3)?,
                })
            })?;
            for r in rows {
                let edge = r?;
                *degree_map.entry(edge.source.clone()).or_insert(0) += 1;
                *degree_map.entry(edge.target.clone()).or_insert(0) += 1;
                edges.push(edge);
            }
        }

        let mut nodes = Vec::new();
        {
            let mut stmt = conn.prepare("SELECT path, title, starred FROM notes ORDER BY path ASC")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)? != 0,
                ))
            })?;
            for r in rows {
                let (path, title, starred) = r?;
                let folder = path
                    .split_once('/')
                    .map(|(top, _)| top.to_string())
                    .unwrap_or_default();
                let degree = degree_map.get(&path).copied().unwrap_or(0);
                nodes.push(VaultGraphNode {
                    path,
                    title,
                    folder,
                    degree,
                    starred,
                });
            }
        }

        Ok(VaultGraph { nodes, edges })
    }

    pub fn list_tags(&self) -> VaultResult<Vec<TagCount>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT tag, COUNT(*) AS cnt FROM tags GROUP BY tag ORDER BY cnt DESC, tag ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(TagCount {
                tag: row.get(0)?,
                count: row.get::<_, i64>(1)? as usize,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn stats(&self, vault_path: &str) -> VaultResult<VaultStats> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let note_count: i64 = conn.query_row("SELECT COUNT(*) FROM notes", [], |r| r.get(0))?;
        let tag_count: i64 =
            conn.query_row("SELECT COUNT(DISTINCT tag) FROM tags", [], |r| r.get(0))?;
        let link_count: i64 = conn.query_row("SELECT COUNT(*) FROM links", [], |r| r.get(0))?;
        let unresolved_link_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM links WHERE target_path IS NULL",
            [],
            |r| r.get(0),
        )?;

        Ok(VaultStats {
            vault_path: vault_path.to_string(),
            note_count: note_count as usize,
            tag_count: tag_count as usize,
            link_count: link_count as usize,
            unresolved_link_count: unresolved_link_count as usize,
        })
    }

    pub fn note_exists(&self, path: &str) -> VaultResult<bool> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let found: Option<i64> = conn
            .query_row("SELECT 1 FROM notes WHERE path = ?1", params![path], |r| r.get(0))
            .optional()?;
        Ok(found.is_some())
    }

    pub fn all_note_paths_and_titles(&self) -> VaultResult<Vec<(String, String)>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare("SELECT path, title FROM notes ORDER BY modified_at DESC, path ASC")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn all_notes_for_lookup(&self) -> VaultResult<Vec<(String, String, Vec<String>)>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT path, title, aliases_json FROM notes ORDER BY modified_at DESC, path ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let path: String = r.get(0)?;
            let title: String = r.get(1)?;
            let aliases_json: String = r.get(2)?;
            let aliases: Vec<String> = serde_json::from_str(&aliases_json).unwrap_or_default();
            Ok((path, title, aliases))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn record_activity(
        &self,
        timestamp: i64,
        actor: &str,
        action: &str,
        path: Option<&str>,
        summary: &str,
    ) -> VaultResult<ActivityEntry> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");

        // Coalesce rapid web autosaves for the same note within 3 minutes so the activity log never floods.
        if actor == "web"
            && action == "update_note"
            && let Some(p) = path
        {
            let recent: Option<(i64, i64)> = conn
                .query_row(
                    "SELECT id, timestamp FROM activity
                     WHERE actor = 'web' AND action = 'update_note' AND path = ?1
                     ORDER BY id DESC LIMIT 1",
                    params![p],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((existing_id, existing_ts)) = recent
                && (timestamp - existing_ts).abs() <= 180
            {
                conn.execute(
                    "UPDATE activity SET timestamp = ?1, summary = ?2 WHERE id = ?3",
                    params![timestamp, summary, existing_id],
                )?;
                return Ok(ActivityEntry {
                    id: existing_id,
                    timestamp,
                    timestamp_iso: unix_to_iso(timestamp),
                    actor: actor.to_string(),
                    action: action.to_string(),
                    path: Some(p.to_string()),
                    summary: summary.to_string(),
                });
            }
        }

        conn.execute(
            "INSERT INTO activity (timestamp, actor, action, path, summary)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![timestamp, actor, action, path, summary],
        )?;
        let id = conn.last_insert_rowid();
        Ok(ActivityEntry {
            id,
            timestamp,
            timestamp_iso: unix_to_iso(timestamp),
            actor: actor.to_string(),
            action: action.to_string(),
            path: path.map(String::from),
            summary: summary.to_string(),
        })
    }

    pub fn list_activity(&self, limit: usize) -> VaultResult<Vec<ActivityEntry>> {
        self.list_activity_filtered(&ActivityFilter {
            limit: Some(limit),
            ..Default::default()
        })
    }

    pub fn list_activity_filtered(&self, filter: &ActivityFilter) -> VaultResult<Vec<ActivityEntry>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let capped = filter.limit.unwrap_or(50).clamp(1, 500) as i64;

        let mut sql = String::from(
            "SELECT id, timestamp, actor, action, path, summary FROM activity WHERE 1=1",
        );
        let mut binds: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(ref p) = filter.path
            && !p.trim().is_empty()
        {
            binds.push(rusqlite::types::Value::Text(p.trim().to_string()));
            sql.push_str(&format!(" AND path = ?{}", binds.len()));
        }
        if let Some(ref a) = filter.actor
            && !a.trim().is_empty()
        {
            binds.push(rusqlite::types::Value::Text(a.trim().to_string()));
            sql.push_str(&format!(" AND actor = ?{}", binds.len()));
        }
        if let Some(since) = filter.since {
            binds.push(rusqlite::types::Value::Integer(since));
            sql.push_str(&format!(" AND timestamp >= ?{}", binds.len()));
        }

        binds.push(rusqlite::types::Value::Integer(capped));
        sql.push_str(&format!(
            " ORDER BY timestamp DESC, id DESC LIMIT ?{}",
            binds.len()
        ));

        let mut stmt = conn.prepare(&sql)?;
        let param_refs: Vec<&dyn rusqlite::ToSql> =
            binds.iter().map(|v| v as &dyn rusqlite::ToSql).collect();
        let rows = stmt.query_map(param_refs.as_slice(), |row| {
            let timestamp: i64 = row.get(1)?;
            Ok(ActivityEntry {
                id: row.get(0)?,
                timestamp,
                timestamp_iso: unix_to_iso(timestamp),
                actor: row.get(2)?,
                action: row.get(3)?,
                path: row.get(4)?,
                summary: row.get(5)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

fn upsert_note_in_tx(tx: &rusqlite::Transaction<'_>, input: &IndexedNoteInput<'_>) -> VaultResult<()> {
    let fm_json = serde_json::to_string(&input.parsed.frontmatter)?;
    let aliases_json = serde_json::to_string(&input.parsed.aliases)?;
    let starred_int = if input.parsed.starred { 1i64 } else { 0i64 };

    tx.execute(
        "INSERT INTO notes (path, title, revision, frontmatter_json, modified_at, size_bytes, body, aliases_json, starred)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(path) DO UPDATE SET
            title = excluded.title,
            revision = excluded.revision,
            frontmatter_json = excluded.frontmatter_json,
            modified_at = excluded.modified_at,
            size_bytes = excluded.size_bytes,
            body = excluded.body,
            aliases_json = excluded.aliases_json,
            starred = excluded.starred",
        params![
            input.path,
            input.parsed.title,
            input.revision,
            fm_json,
            input.modified_at,
            input.size_bytes as i64,
            input.parsed.body,
            aliases_json,
            starred_int,
        ],
    )?;

    tx.execute("DELETE FROM notes_fts WHERE path = ?1", params![input.path])?;
    let tags_joined = input.parsed.tags.join(" ");
    let title_with_aliases = if input.parsed.aliases.is_empty() {
        input.parsed.title.clone()
    } else {
        format!("{} {}", input.parsed.title, input.parsed.aliases.join(" "))
    };
    tx.execute(
        "INSERT INTO notes_fts (path, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
        params![input.path, title_with_aliases, tags_joined, input.parsed.body],
    )?;

    tx.execute("DELETE FROM tags WHERE note_path = ?1", params![input.path])?;
    for tag in &input.parsed.tags {
        tx.execute(
            "INSERT OR IGNORE INTO tags (note_path, tag) VALUES (?1, ?2)",
            params![input.path, tag],
        )?;
    }

    tx.execute("DELETE FROM links WHERE source_path = ?1", params![input.path])?;
    for link in &input.parsed.links {
        let kind = if link.is_markdown { "markdown" } else { "wikilink" };
        tx.execute(
            "INSERT INTO links (source_path, target_raw, target_path, alias, heading, link_kind)
             VALUES (?1, ?2, NULL, ?3, ?4, ?5)",
            params![input.path, link.target_raw, link.alias, link.heading, kind],
        )?;
    }

    tx.execute("DELETE FROM headings WHERE note_path = ?1", params![input.path])?;
    for h in &input.parsed.headings {
        tx.execute(
            "INSERT INTO headings (note_path, level, text, line) VALUES (?1, ?2, ?3, ?4)",
            params![input.path, h.level as i64, h.text, h.file_line as i64],
        )?;
    }

    Ok(())
}

fn delete_note_in_tx(tx: &rusqlite::Transaction<'_>, path: &str) -> VaultResult<()> {
    tx.execute("DELETE FROM notes_fts WHERE path = ?1", params![path])?;
    tx.execute("DELETE FROM notes WHERE path = ?1", params![path])?;
    Ok(())
}

fn resolve_all_links_in_tx(tx: &rusqlite::Transaction<'_>) -> VaultResult<()> {
    let mut entries: Vec<(String, String, Vec<String>)> = Vec::new();
    {
        let mut stmt = tx.prepare("SELECT path, title, aliases_json FROM notes")?;
        let rows = stmt.query_map([], |r| {
            let p: String = r.get(0)?;
            let t: String = r.get(1)?;
            let aj: String = r.get(2)?;
            let aliases: Vec<String> = serde_json::from_str(&aj).unwrap_or_default();
            Ok((p, t, aliases))
        })?;
        for row in rows {
            entries.push(row?);
        }
    }

    let wiki_lookup = build_canonical_target_map(&entries);
    let exact_lookup = build_exact_path_map(&entries);

    let mut link_rows: Vec<(i64, String, String)> = Vec::new();
    {
        let mut stmt = tx.prepare("SELECT id, target_raw, link_kind FROM links")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            link_rows.push(row?);
        }
    }

    let mut update_stmt = tx.prepare("UPDATE links SET target_path = ?1 WHERE id = ?2")?;
    for (id, target_raw, link_kind) in link_rows {
        let resolved = if link_kind == "markdown" {
            resolve_wikilink_target(&exact_lookup, &target_raw)
        } else {
            resolve_wikilink_target(&wiki_lookup, &target_raw)
        };
        update_stmt.execute(params![resolved, id])?;
    }

    Ok(())
}

fn load_all_tags_map(conn: &Connection) -> VaultResult<HashMap<String, Vec<String>>> {
    let mut stmt = conn.prepare("SELECT note_path, tag FROM tags ORDER BY tag ASC")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows {
        let (path, tag) = row?;
        map.entry(path).or_default().push(tag);
    }
    Ok(map)
}

fn frontmatter_value_matches(val: &Value, expected: &str) -> bool {
    match val {
        Value::String(s) => s.eq_ignore_ascii_case(expected),
        Value::Bool(b) => b.to_string().eq_ignore_ascii_case(expected),
        Value::Number(n) => n.to_string() == expected,
        Value::Array(arr) => arr.iter().any(|item| frontmatter_value_matches(item, expected)),
        _ => false,
    }
}

struct ParsedSearchQuery {
    fts_expr: Option<String>,
    folder_prefixes: Vec<String>,
    required_tags: Vec<String>,
    excluded_fts_terms: Vec<String>,
}

/// Parse user search input with support for:
/// - `"exact phrase"`
/// - `OR` boolean operator
/// - `-exclude` negation
/// - `tag:foo` and `path:folder` inline operators
fn parse_search_query(raw: &str, folder: Option<&str>, tag: Option<&str>) -> ParsedSearchQuery {
    let mut folder_prefixes = Vec::new();
    let mut required_tags = Vec::new();

    if let Some(f) = folder {
        let trimmed = f.trim().trim_matches('/');
        if !trimmed.is_empty() {
            folder_prefixes.push(format!("{trimmed}/"));
        }
    }
    if let Some(t) = tag {
        let norm = normalize_tag(t);
        if !norm.is_empty() {
            required_tags.push(norm);
        }
    }

    // Tokenize respecting double-quoted phrases.
    let mut tokens: Vec<(String, bool /* quoted */)> = Vec::new();
    let mut chars = raw.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let mut phrase = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                phrase.push(c);
            }
            if !phrase.trim().is_empty() {
                tokens.push((phrase.trim().to_string(), true));
            }
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                word.push(c);
                chars.next();
            }
            if !word.is_empty() {
                tokens.push((word, false));
            }
        }
    }

    let mut positive_parts: Vec<String> = Vec::new();
    let mut negative_parts: Vec<String> = Vec::new();
    let mut pending_or = false;

    for (tok, quoted) in tokens {
        if !quoted {
            if tok == "OR" {
                if !positive_parts.is_empty() {
                    pending_or = true;
                }
                continue;
            }
            if let Some(tag_val) = tok.strip_prefix("tag:") {
                let norm = normalize_tag(tag_val);
                if !norm.is_empty() {
                    required_tags.push(norm);
                }
                continue;
            }
            if let Some(path_val) = tok.strip_prefix("path:") {
                let trimmed = path_val.trim().trim_matches('/');
                if !trimmed.is_empty() {
                    folder_prefixes.push(trimmed.to_string());
                }
                continue;
            }
            if let Some(neg) = tok.strip_prefix('-')
                && !neg.trim().is_empty()
            {
                let escaped = neg.trim().replace('"', "\"\"");
                negative_parts.push(format!("\"{escaped}\"*"));
                continue;
            }
        }

        let term = if quoted {
            let escaped = tok.replace('"', "\"\"");
            format!("\"{escaped}\"")
        } else {
            let escaped = tok.replace('"', "\"\"");
            format!("\"{escaped}\"*")
        };

        if pending_or {
            if let Some(prev) = positive_parts.pop() {
                positive_parts.push(format!("({prev} OR {term})"));
            } else {
                positive_parts.push(term);
            }
            pending_or = false;
        } else {
            positive_parts.push(term);
        }
    }

    let fts_expr = if positive_parts.is_empty() {
        None
    } else {
        let mut expr = positive_parts.join(" AND ");
        for neg in &negative_parts {
            expr.push_str(&format!(" NOT {neg}"));
        }
        Some(expr)
    };

    ParsedSearchQuery {
        fts_expr,
        folder_prefixes,
        required_tags,
        excluded_fts_terms: negative_parts,
    }
}

fn search_metadata_only(
    conn: &Connection,
    all_tags: &HashMap<String, Vec<String>>,
    folder_prefixes: &[String],
    required_tags: &[String],
    excluded_fts_terms: &[String],
    limit: i64,
) -> VaultResult<Vec<SearchHit>> {
    let mut sql = String::from("SELECT path, title, substr(body, 1, 180) FROM notes WHERE 1=1");
    let mut binds: Vec<String> = Vec::new();

    for prefix in folder_prefixes {
        let idx = binds.len() + 1;
        sql.push_str(&format!(" AND (path LIKE ?{idx} ESCAPE '\\')"));
        binds.push(format!("{}%", escape_like(prefix)));
    }
    for req_tag in required_tags {
        let exact_idx = binds.len() + 1;
        let nested_idx = binds.len() + 2;
        sql.push_str(&format!(
            " AND EXISTS (SELECT 1 FROM tags t WHERE t.note_path = notes.path AND (t.tag = ?{exact_idx} OR t.tag LIKE ?{nested_idx} ESCAPE '\\'))"
        ));
        binds.push(req_tag.clone());
        binds.push(format!("{}/%", escape_like(req_tag)));
    }
    for excl in excluded_fts_terms {
        let idx = binds.len() + 1;
        sql.push_str(&format!(
            " AND notes.path NOT IN (SELECT path FROM notes_fts WHERE notes_fts MATCH ?{idx})"
        ));
        binds.push(excl.clone());
    }
    let lim_idx = binds.len() + 1;
    sql.push_str(&format!(" ORDER BY modified_at DESC LIMIT ?{lim_idx}"));

    let mut stmt = conn.prepare(&sql)?;
    let mut param_refs: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(binds.len() + 1);
    for s in &binds {
        param_refs.push(s);
    }
    param_refs.push(&limit);

    let rows = stmt.query_map(param_refs.as_slice(), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut hits = Vec::new();
    for row in rows {
        let (path, title, snippet) = row?;
        let tags = all_tags.get(&path).cloned().unwrap_or_default();
        hits.push(SearchHit {
            path,
            title,
            snippet: snippet.trim().to_string(),
            tags,
            score: 1.0,
        });
    }
    Ok(hits)
}

fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
