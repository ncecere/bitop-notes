use std::collections::BTreeMap;

use bitop_core::{NoteSummary, ParaConfig};

#[derive(Debug, Clone)]
pub struct FolderNode {
    pub path: String,
    pub name: String,
    pub folders: Vec<FolderNode>,
    pub notes: Vec<NoteSummary>,
    pub total_notes: usize,
    pub default_open: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    Name,
    Modified,
}

/// Build a true recursive nested folder tree ordered by PARA buckets first.
pub fn build_folder_tree(
    notes: &[NoteSummary],
    para: &ParaConfig,
    active_path: Option<&str>,
    sort: SortOrder,
) -> Vec<FolderNode> {
    #[derive(Default)]
    struct RawNode {
        children: BTreeMap<String, RawNode>,
        notes: Vec<NoteSummary>,
    }

    let mut root = RawNode::default();

    if para.enabled {
        for (_, folder) in para.all_folders() {
            if !folder.is_empty() {
                insert_folder_path(&mut root, folder);
            }
        }
    }

    fn insert_folder_path<'a>(node: &'a mut RawNode, folder: &str) -> &'a mut RawNode {
        let mut curr = node;
        for seg in folder.split('/').filter(|s| !s.is_empty()) {
            curr = curr.children.entry(seg.to_string()).or_default();
        }
        curr
    }

    for note in notes {
        match note.path.rsplit_once('/') {
            Some((dir, _)) => {
                let target = insert_folder_path(&mut root, dir);
                target.notes.push(note.clone());
            }
            None => {
                root.notes.push(note.clone());
            }
        }
    }

    fn finalize(
        path: String,
        name: String,
        mut raw: RawNode,
        active_path: Option<&str>,
        sort: SortOrder,
    ) -> FolderNode {
        match sort {
            SortOrder::Name => raw.notes.sort_by_key(|a| a.title.to_lowercase()),
            SortOrder::Modified => raw.notes.sort_by_key(|a| std::cmp::Reverse(a.modified_at)),
        }

        let mut folders: Vec<FolderNode> = raw
            .children
            .into_iter()
            .map(|(child_name, child_raw)| {
                let child_path = if path.is_empty() {
                    child_name.clone()
                } else {
                    format!("{path}/{child_name}")
                };
                finalize(child_path, child_name, child_raw, active_path, sort)
            })
            .collect();

        folders.sort_by_key(|f| f.name.to_lowercase());
        let total_notes = raw.notes.len() + folders.iter().map(|f| f.total_notes).sum::<usize>();
        let is_active_branch = active_path.is_some_and(|p| {
            if path.is_empty() {
                !p.contains('/')
            } else {
                p.starts_with(&format!("{path}/"))
            }
        });
        let default_open = is_active_branch || total_notes > 0;

        FolderNode {
            path,
            name,
            folders,
            notes: raw.notes,
            total_notes,
            default_open,
        }
    }

    let mut top_nodes: Vec<FolderNode> = Vec::new();

    // Emit PARA top-level folders in configured PARA order first.
    if para.enabled {
        for (_, folder) in para.all_folders() {
            if !folder.is_empty()
                && let Some(raw) = root.children.remove(folder)
            {
                top_nodes.push(finalize(
                    folder.to_string(),
                    folder.to_string(),
                    raw,
                    active_path,
                    sort,
                ));
            }
        }
    }

    // Any remaining custom folders alphabetically.
    for (name, raw) in root.children {
        top_nodes.push(finalize(name.clone(), name, raw, active_path, sort));
    }

    // Any loose root-level notes.
    if !root.notes.is_empty() {
        let count = root.notes.len();
        top_nodes.push(FolderNode {
            path: String::new(),
            name: "/ (root)".to_string(),
            folders: Vec::new(),
            notes: root.notes,
            total_notes: count,
            default_open: true,
        });
    }

    top_nodes
}

/// Collect all existing folder paths for Rename/Move destination pickers.
pub fn collect_folder_paths(nodes: &[FolderNode]) -> Vec<String> {
    fn walk(nodes: &[FolderNode], out: &mut Vec<String>) {
        for n in nodes {
            if !n.path.is_empty() {
                out.push(n.path.clone());
            }
            walk(&n.folders, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, &mut out);
    out
}
