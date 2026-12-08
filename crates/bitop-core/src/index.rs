use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value};

use crate::error::VaultResult;
use crate::model::{
    ActivityEntry, Backlink, GraphEdge, GraphNeighbors, GraphNode, Heading, ListNotesFilter,
    NoteLink, NoteSummary, SearchHit, TagCount, VaultStats,
};
use crate::parser::{ParsedNote, normalize_tag, strip_md_ext};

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
                body TEXT NOT NULL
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
                heading TEXT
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

    pub fn list_notes(&self, filter: &ListNotesFilter) -> VaultResult<Vec<NoteSummary>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT path, title, revision, frontmatter_json, modified_at, size_bytes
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
            Ok((path, title, revision, fm_json, modified_at, size_bytes as u64))
        })?;

        let mut results = Vec::new();
        for row in rows {
            let (path, title, revision, fm_json, modified_at, size_bytes) = row?;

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

            results.push(NoteSummary {
                path,
                title,
                revision,
                tags,
                frontmatter,
                modified_at,
                size_bytes,
            });
        }

        let offset = filter.offset.unwrap_or(0);
        let limit = filter.limit.unwrap_or(200).min(1000);
        Ok(results.into_iter().skip(offset).take(limit).collect())
    }

    pub fn search_notes(
        &self,
        query: &str,
        folder: Option<&str>,
        tag: Option<&str>,
        limit: usize,
    ) -> VaultResult<Vec<SearchHit>> {
        let Some(fts_query) = build_fts_query(query) else {
            return Ok(Vec::new());
        };

        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let all_tags = load_all_tags_map(&conn)?;

        let normalized_folder = folder.map(|f| {
            let trimmed = f.trim().trim_matches('/');
            if trimmed.is_empty() {
                String::new()
            } else {
                format!("{trimmed}/")
            }
        });
        let normalized_tag = tag.map(normalize_tag);

        let mut stmt = conn.prepare(
            "SELECT f.path, n.title, snippet(notes_fts, 3, '«', '»', '…', 24), bm25(notes_fts, 0.0, 5.0, 3.0, 1.0) AS rank
             FROM notes_fts f
             JOIN notes n ON n.path = f.path
             WHERE notes_fts MATCH ?1
             ORDER BY rank ASC
             LIMIT ?2",
        )?;

        let fetch_limit = (limit.clamp(1, 200) * 4) as i64;
        let rows = stmt.query_map(params![fts_query, fetch_limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
            ))
        })?;

        let mut hits = Vec::new();
        for row in rows {
            let (path, title, snippet, rank) = row?;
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
            hits.push(SearchHit {
                path,
                title,
                snippet,
                tags,
                score: -rank, // Higher score is better for callers
            });
            if hits.len() >= limit.clamp(1, 200) {
                break;
            }
        }
        Ok(hits)
    }

    pub fn get_outgoing_links(&self, path: &str) -> VaultResult<Vec<NoteLink>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let mut stmt = conn.prepare(
            "SELECT target_raw, target_path, alias, heading
             FROM links
             WHERE source_path = ?1
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![path], |row| {
            Ok(NoteLink {
                target_raw: row.get(0)?,
                target_path: row.get(1)?,
                alias: row.get(2)?,
                heading: row.get(3)?,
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
            Ok(Heading {
                level: row.get::<_, i64>(0)? as u8,
                text: row.get(1)?,
                line: row.get::<_, i64>(2)? as usize,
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

    pub fn record_activity(
        &self,
        timestamp: i64,
        actor: &str,
        action: &str,
        path: Option<&str>,
        summary: &str,
    ) -> VaultResult<ActivityEntry> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        conn.execute(
            "INSERT INTO activity (timestamp, actor, action, path, summary)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![timestamp, actor, action, path, summary],
        )?;
        let id = conn.last_insert_rowid();
        Ok(ActivityEntry {
            id,
            timestamp,
            actor: actor.to_string(),
            action: action.to_string(),
            path: path.map(String::from),
            summary: summary.to_string(),
        })
    }

    pub fn list_activity(&self, limit: usize) -> VaultResult<Vec<ActivityEntry>> {
        let conn = self.conn.lock().expect("sqlite lock poisoned");
        let capped = limit.clamp(1, 500) as i64;
        let mut stmt = conn.prepare(
            "SELECT id, timestamp, actor, action, path, summary
             FROM activity
             ORDER BY timestamp DESC, id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![capped], |row| {
            Ok(ActivityEntry {
                id: row.get(0)?,
                timestamp: row.get(1)?,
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

    tx.execute(
        "INSERT INTO notes (path, title, revision, frontmatter_json, modified_at, size_bytes, body)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(path) DO UPDATE SET
            title = excluded.title,
            revision = excluded.revision,
            frontmatter_json = excluded.frontmatter_json,
            modified_at = excluded.modified_at,
            size_bytes = excluded.size_bytes,
            body = excluded.body",
        params![
            input.path,
            input.parsed.title,
            input.revision,
            fm_json,
            input.modified_at,
            input.size_bytes as i64,
            input.parsed.body,
        ],
    )?;

    tx.execute("DELETE FROM notes_fts WHERE path = ?1", params![input.path])?;
    let tags_joined = input.parsed.tags.join(" ");
    tx.execute(
        "INSERT INTO notes_fts (path, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
        params![input.path, input.parsed.title, tags_joined, input.parsed.body],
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
        tx.execute(
            "INSERT INTO links (source_path, target_raw, target_path, alias, heading)
             VALUES (?1, ?2, NULL, ?3, ?4)",
            params![input.path, link.target_raw, link.alias, link.heading],
        )?;
    }

    tx.execute("DELETE FROM headings WHERE note_path = ?1", params![input.path])?;
    for h in &input.parsed.headings {
        tx.execute(
            "INSERT INTO headings (note_path, level, text, line) VALUES (?1, ?2, ?3, ?4)",
            params![input.path, h.level as i64, h.text, h.line as i64],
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
    let mut exact_ci: HashMap<String, String> = HashMap::new();
    let mut no_ext_ci: HashMap<String, String> = HashMap::new();
    let mut stem_ci: HashMap<String, Vec<String>> = HashMap::new();

    {
        let mut stmt = tx.prepare("SELECT path FROM notes")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        for row in rows {
            let p = row?;
            let lower = p.to_ascii_lowercase();
            let no_ext = strip_md_ext(&lower).to_string();
            let stem = Path::new(&no_ext)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&no_ext)
                .to_string();
            exact_ci.insert(lower, p.clone());
            no_ext_ci.insert(no_ext, p.clone());
            stem_ci.entry(stem).or_default().push(p);
        }
    }

    let mut link_rows: Vec<(i64, String)> = Vec::new();
    {
        let mut stmt = tx.prepare("SELECT id, target_raw FROM links")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            link_rows.push(row?);
        }
    }

    let mut update_stmt = tx.prepare("UPDATE links SET target_path = ?1 WHERE id = ?2")?;
    for (id, target_raw) in link_rows {
        let norm = target_raw
            .trim()
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let norm_no_ext = strip_md_ext(&norm);

        let resolved = exact_ci
            .get(&norm)
            .or_else(|| no_ext_ci.get(norm_no_ext))
            .or_else(|| {
                stem_ci
                    .get(norm_no_ext)
                    .and_then(|candidates| if candidates.len() == 1 { candidates.first() } else { None })
            })
            .cloned();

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

fn build_fts_query(raw: &str) -> Option<String> {
    let terms: Vec<String> = raw
        .split_whitespace()
        .filter_map(|word| {
            let cleaned = word.trim();
            if cleaned.is_empty() {
                return None;
            }
            let escaped = cleaned.replace('"', "\"\"");
            Some(format!("\"{escaped}\"*"))
        })
        .collect();
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}
