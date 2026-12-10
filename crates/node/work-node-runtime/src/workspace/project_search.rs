//! Bounded search over the same project-relative paths as the file browser.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use work_node_api::api::{
    ProjectSearchHit, ProjectSearchMode, ProjectSearchQuery, ProjectSearchResults,
};

use super::{
    LocalError, LocalWorkspace, WorkspaceError, directory::browsable,
    project_file_save::open_regular_file, resources::invalid,
};

const MAX_ENTRIES: usize = 50_000;
const MAX_HITS: usize = 100;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_TEXT_BYTES: u64 = 64 * MAX_FILE_BYTES;
const MAX_TIME: Duration = Duration::from_secs(5);

impl LocalWorkspace {
    pub async fn project_search(
        &self,
        project: &str,
        query: ProjectSearchQuery,
    ) -> Result<ProjectSearchResults, WorkspaceError> {
        let root = self.project_root(project)?;
        tokio::task::spawn_blocking(move || search(&root, &query))
            .await
            .map_err(|_| invalid("project search worker failed"))?
    }
}

fn start_directory(root: &Path, relative: &str) -> Result<(PathBuf, PathBuf), WorkspaceError> {
    if relative.len() > 4096
        || relative.contains(['\\', ':'])
        || relative.chars().any(char::is_control)
        || (!relative.is_empty()
            && relative
                .split('/')
                .any(|part| part.is_empty() || matches!(part, "." | "..")))
        || !browsable(Path::new(relative))
    {
        return Err(invalid("expected a browsable project directory"));
    }
    let root = root.canonicalize().map_err(LocalError::from)?;
    let directory = root.join(relative);
    // File-tree entries exclude links. Apply the same rule to an explicit search scope.
    let mut cursor = root.clone();
    for component in Path::new(relative).components() {
        cursor.push(component);
        if !ordinary_directory(&cursor) {
            return Err(invalid("expected an ordinary project directory"));
        }
    }
    Ok((root, directory))
}

fn ordinary_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir() && !reparse_point(&metadata))
}

fn reparse_point(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

struct Search<'a> {
    root: &'a Path,
    needle: &'a str,
    mode: ProjectSearchMode,
    hits: Vec<ProjectSearchHit>,
    visited: usize,
    bytes: u64,
    deadline: Instant,
    truncated: bool,
}

fn search(
    root: &Path,
    request: &ProjectSearchQuery,
) -> Result<ProjectSearchResults, WorkspaceError> {
    let needle = match request.mode {
        ProjectSearchMode::FileName => request.query.trim(),
        ProjectSearchMode::Text => &request.query,
    };
    if needle.is_empty() || needle.len() > 256 || needle.chars().any(char::is_control) {
        return Err(invalid("enter a single-line search query up to 256 bytes"));
    }
    let needle = needle.to_lowercase();
    let (root, directory) = start_directory(root, &request.directory)?;
    let mut search = Search {
        root: &root,
        needle: &needle,
        mode: request.mode,
        hits: Vec::new(),
        visited: 0,
        bytes: 0,
        deadline: Instant::now() + MAX_TIME,
        truncated: false,
    };
    search.visit(&directory)?;
    Ok(search.finish())
}

impl Search<'_> {
    fn visit(&mut self, directory: &Path) -> Result<(), WorkspaceError> {
        let mut pending = vec![directory.to_owned()];
        while let Some(directory) = pending.pop() {
            if !ordinary_directory(&directory) {
                continue;
            }
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if pending.is_empty() && self.visited == 0 => {
                    return Err(LocalError::from(error).into());
                }
                Err(_) => continue,
            };
            for entry in entries {
                self.visited += 1;
                if self.visited > MAX_ENTRIES
                    || Instant::now() >= self.deadline
                    || self.bytes >= MAX_TEXT_BYTES
                {
                    self.truncated = true;
                    return Ok(());
                }
                let Ok(entry) = entry else { continue };
                let full = entry.path();
                let Ok(relative) = full.strip_prefix(self.root) else {
                    continue;
                };
                if !browsable(relative) {
                    continue;
                }
                let Ok(metadata) = fs::symlink_metadata(&full) else {
                    continue;
                };
                if reparse_point(&metadata) {
                    continue;
                }
                if metadata.is_dir() {
                    pending.push(full);
                } else if metadata.is_file() {
                    let Some(relative) = relative.to_str() else {
                        continue;
                    };
                    let path = relative.replace(std::path::MAIN_SEPARATOR, "/");
                    if self.mode == ProjectSearchMode::FileName {
                        if path.to_lowercase().contains(self.needle) {
                            self.hits.push(ProjectSearchHit {
                                path,
                                line: None,
                                preview: String::new(),
                            });
                        }
                    } else if metadata.len() <= MAX_FILE_BYTES && !self.text_hits(&full, &path) {
                        self.truncated = true;
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    fn text_hits(&mut self, full: &Path, relative: &str) -> bool {
        let mut bytes = Vec::new();
        let budget = MAX_FILE_BYTES.min(MAX_TEXT_BYTES - self.bytes);
        let Ok(file) = open_regular_file(full, false) else {
            return true;
        };
        if file.take(budget + 1).read_to_end(&mut bytes).is_err() {
            return true;
        }
        self.bytes += bytes.len() as u64;
        if bytes.len() as u64 > budget || bytes.contains(&0) {
            return true;
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return true;
        };
        for (index, line) in (1_u32..).zip(text.lines()) {
            if line.to_lowercase().contains(self.needle) {
                if self.hits.len() == MAX_HITS {
                    return false;
                }
                self.hits.push(ProjectSearchHit {
                    path: relative.to_owned(),
                    line: Some(index),
                    preview: line.trim().chars().take(240).collect(),
                });
            }
        }
        true
    }

    fn finish(mut self) -> ProjectSearchResults {
        if self.mode == ProjectSearchMode::FileName {
            let rank = |path: &str| {
                let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
                if name == self.needle {
                    0
                } else if name.starts_with(self.needle) {
                    1
                } else if name.contains(self.needle) {
                    2
                } else {
                    3
                }
            };
            self.hits
                .sort_by_cached_key(|hit| (rank(&hit.path), hit.path.clone()));
        } else {
            self.hits.sort_unstable_by(|left, right| {
                (&left.path, left.line).cmp(&(&right.path, right.line))
            });
        }
        self.truncated |= self.hits.len() > MAX_HITS;
        self.hits.truncate(MAX_HITS);
        ProjectSearchResults {
            hits: self.hits,
            truncated: self.truncated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_text_search_reports_one_based_lines_and_skips_hidden_and_binary_files() {
        let root = tempfile::tempdir().unwrap();
        for name in ["src", "docs", ".git"] {
            fs::create_dir(root.path().join(name)).unwrap();
        }
        fs::write(root.path().join("src/main.rs"), "first\n/* FixTure */\n").unwrap();
        fs::write(root.path().join("src/raw.bin"), b"fixture\0").unwrap();
        fs::write(root.path().join("docs/guide.md"), "fixture\n").unwrap();
        fs::write(root.path().join(".git/hidden"), "fixture\n").unwrap();
        let mut query = ProjectSearchQuery {
            mode: ProjectSearchMode::Text,
            directory: "src".into(),
            query: "fixture".into(),
        };
        let hits = search(root.path(), &query).unwrap().hits;
        assert_eq!(
            hits,
            [ProjectSearchHit {
                path: "src/main.rs".into(),
                line: Some(2),
                preview: "/* FixTure */".into()
            }]
        );
        query.directory.clear();
        assert_eq!(search(root.path(), &query).unwrap().hits.len(), 2);
        query.directory = "../escape".into();
        assert!(search(root.path(), &query).is_err());
    }

    #[test]
    fn filename_search_prefers_basenames_and_caps_the_result_list() {
        let root = tempfile::tempdir().unwrap();
        for index in 0..120 {
            fs::write(root.path().join(format!("file{index}.rs")), "").unwrap();
        }
        fs::write(root.path().join("file"), "").unwrap();
        let result = search(
            root.path(),
            &ProjectSearchQuery {
                mode: ProjectSearchMode::FileName,
                directory: String::new(),
                query: "FILE".into(),
            },
        )
        .unwrap();
        assert_eq!(result.hits.len(), MAX_HITS);
        assert_eq!(result.hits[0].path, "file");
        assert!(result.truncated);
    }
}
