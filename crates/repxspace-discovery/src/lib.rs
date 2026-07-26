use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::{DirEntry, WalkBuilder};
use repxspace_config::{ScanConfig, WorkspaceConfig, expand_home, reject_unsafe_root};
use repxspace_core::{Repository, RepositoryId, RepositoryMetadata, WorkspaceId, WorktreeKind};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use thiserror::Error;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const HARD_EXCLUSIONS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".output",
    ".turbo",
    ".cache",
    ".parcel-cache",
    "coverage",
    "vendor",
    ".venv",
    "venv",
    "__pycache__",
    ".gradle",
    ".idea",
    ".vscode",
    "Library",
    "AppData",
];

#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error("workspace root is unavailable: {0}")]
    RootUnavailable(PathBuf),
    #[error("workspace root is unsafe: {0}")]
    UnsafeRoot(String),
    #[error("failed to inspect {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoveryWarning {
    DirectoryLimitReached,
    RepositoryLimitReached,
    Cancelled,
    Inaccessible(PathBuf),
    SymlinkEscape(PathBuf),
    MalformedGitFile(PathBuf),
}

#[derive(Debug, Default)]
pub struct DiscoveryResult {
    pub repositories: Vec<Repository>,
    pub warnings: Vec<DiscoveryWarning>,
    pub directories_visited: usize,
}

pub fn discover(
    workspace: &WorkspaceConfig,
    scan: &ScanConfig,
    cancellation: &CancellationToken,
) -> Result<DiscoveryResult, DiscoveryError> {
    let expanded = expand_home(&workspace.path)
        .map_err(|error| DiscoveryError::UnsafeRoot(error.to_string()))?;
    reject_unsafe_root(&expanded).map_err(|error| DiscoveryError::UnsafeRoot(error.to_string()))?;
    let root = expanded
        .canonicalize()
        .map_err(|_| DiscoveryError::RootUnavailable(expanded.clone()))?;
    if !root.is_dir() {
        return Err(DiscoveryError::RootUnavailable(root));
    }

    let workspace_id = WorkspaceId(Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("repxspace:workspace:{}:{}", workspace.name, root.display()).as_bytes(),
    ));
    let found = Arc::new(Mutex::new(Vec::<FoundRepository>::new()));
    let warnings = Arc::new(Mutex::new(Vec::new()));
    let found_for_filter = Arc::clone(&found);
    let warnings_for_filter = Arc::clone(&warnings);
    let root_for_filter = root.clone();
    let include_nested = scan.include_nested_repositories;
    let follow_links = scan.follow_symlinks;
    let includes = build_globset(&workspace.include);
    let excludes = build_globset(&workspace.exclude);
    let includes_for_filter = includes.clone();
    let excludes_for_filter = excludes.clone();

    let mut builder = WalkBuilder::new(&root);
    builder
        .hidden(!scan.scan_hidden_directories)
        .follow_links(follow_links)
        .max_depth(Some(workspace.max_depth.unwrap_or(scan.maximum_depth)))
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .threads(1)
        .filter_entry(move |entry| {
            if is_hard_excluded(entry) {
                return false;
            }
            let relative = entry
                .path()
                .strip_prefix(&root_for_filter)
                .unwrap_or_else(|_| entry.path());
            if entry.depth() > 0 && excludes_for_filter.is_match(relative) {
                return false;
            }
            if follow_links && entry.path_is_symlink() {
                match entry.path().canonicalize() {
                    Ok(target) if target.starts_with(&root_for_filter) => {}
                    _ => {
                        warnings_for_filter
                            .lock()
                            .expect("discovery warning lock")
                            .push(DiscoveryWarning::SymlinkEscape(entry.path().to_path_buf()));
                        return false;
                    }
                }
            }
            if entry.file_type().is_some_and(|kind| kind.is_dir())
                && let Some(repository) = detect_repository(entry.path())
            {
                if includes_for_filter.is_empty() || includes_for_filter.is_match(relative) {
                    found_for_filter
                        .lock()
                        .expect("discovery result lock")
                        .push(repository);
                }
                return include_nested;
            }
            true
        });

    let mut directories = 0;
    for entry in builder.build() {
        if cancellation.is_cancelled() {
            warnings
                .lock()
                .expect("discovery warning lock")
                .push(DiscoveryWarning::Cancelled);
            break;
        }
        match entry {
            Ok(entry) if entry.file_type().is_some_and(|kind| kind.is_dir()) => {
                directories += 1;
                if directories >= scan.maximum_directories {
                    warnings
                        .lock()
                        .expect("discovery warning lock")
                        .push(DiscoveryWarning::DirectoryLimitReached);
                    break;
                }
                if found.lock().expect("discovery result lock").len() >= scan.maximum_repositories {
                    warnings
                        .lock()
                        .expect("discovery warning lock")
                        .push(DiscoveryWarning::RepositoryLimitReached);
                    break;
                }
            }
            Ok(_) => {}
            Err(error) => {
                warnings.lock().expect("discovery warning lock").push(
                    DiscoveryWarning::Inaccessible(PathBuf::from(error.to_string())),
                );
            }
        }
    }

    let mut repositories = found
        .lock()
        .expect("discovery result lock")
        .drain(..)
        .filter_map(|found| {
            let path = found.path.canonicalize().ok()?;
            if !path.starts_with(&root) {
                return None;
            }
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(Repository {
                id: RepositoryId(Uuid::new_v5(
                    &Uuid::NAMESPACE_URL,
                    format!("repxspace:repository:{}", path.display()).as_bytes(),
                )),
                name,
                path,
                workspace: workspace_id,
                git_dir: found.git_dir,
                worktree_kind: found.kind,
                metadata: RepositoryMetadata::default(),
            })
        })
        .collect::<Vec<_>>();
    repositories.sort_by(|left, right| left.path.cmp(&right.path));
    repositories.dedup_by(|left, right| left.path == right.path);

    Ok(DiscoveryResult {
        repositories,
        warnings: warnings.lock().expect("discovery warning lock").clone(),
        directories_visited: directories,
    })
}

fn build_globset(patterns: &[String]) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        if let Ok(pattern) = Glob::new(pattern) {
            builder.add(pattern);
        }
    }
    builder.build().expect("validated glob set")
}

pub fn explicit_repository(
    path: &Path,
    workspace_name: &str,
    workspace_root: &Path,
) -> Result<Repository, DiscoveryError> {
    let path = path
        .canonicalize()
        .map_err(|_| DiscoveryError::RootUnavailable(path.to_path_buf()))?;
    let found =
        detect_repository(&path).ok_or_else(|| DiscoveryError::RootUnavailable(path.clone()))?;
    let root = workspace_root
        .canonicalize()
        .unwrap_or_else(|_| workspace_root.to_path_buf());
    let workspace = WorkspaceId(Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("repxspace:workspace:{workspace_name}:{}", root.display()).as_bytes(),
    ));
    Ok(Repository {
        id: RepositoryId(Uuid::new_v5(
            &Uuid::NAMESPACE_URL,
            format!("repxspace:repository:{}", path.display()).as_bytes(),
        )),
        name: path.file_name().map_or_else(
            || "repository".into(),
            |name| name.to_string_lossy().into_owned(),
        ),
        path,
        workspace,
        git_dir: found.git_dir,
        worktree_kind: found.kind,
        metadata: RepositoryMetadata::default(),
    })
}

#[derive(Debug)]
struct FoundRepository {
    path: PathBuf,
    git_dir: PathBuf,
    kind: WorktreeKind,
}

fn detect_repository(path: &Path) -> Option<FoundRepository> {
    let dot_git = path.join(".git");
    if dot_git.is_dir() {
        return Some(FoundRepository {
            path: path.to_path_buf(),
            git_dir: dot_git,
            kind: WorktreeKind::Main,
        });
    }
    if dot_git.is_file()
        && let Ok(content) = fs::read_to_string(&dot_git)
        && let Some(value) = content.trim().strip_prefix("gitdir:")
    {
        let candidate = PathBuf::from(value.trim());
        let git_dir = if candidate.is_absolute() {
            candidate
        } else {
            path.join(candidate)
        };
        return Some(FoundRepository {
            path: path.to_path_buf(),
            git_dir,
            kind: WorktreeKind::Linked,
        });
    }
    if path.join("HEAD").is_file()
        && path.join("objects").is_dir()
        && (path.join("refs").is_dir() || path.join("packed-refs").is_file())
    {
        return Some(FoundRepository {
            path: path.to_path_buf(),
            git_dir: path.to_path_buf(),
            kind: WorktreeKind::Bare,
        });
    }
    None
}

fn is_hard_excluded(entry: &DirEntry) -> bool {
    entry.depth() > 0
        && entry
            .file_name()
            .to_str()
            .is_some_and(|name| HARD_EXCLUSIONS.contains(&name))
}

#[cfg(test)]
mod tests {
    use super::discover;
    use repxspace_config::{ScanConfig, WorkspaceConfig};
    use repxspace_core::WorktreeKind;
    use std::fs;
    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;

    fn workspace(path: &std::path::Path) -> WorkspaceConfig {
        WorkspaceConfig {
            name: "test".into(),
            path: path.into(),
            max_depth: None,
            include: vec!["**".into()],
            exclude: Vec::new(),
            tags: Vec::new(),
            archived: false,
        }
    }

    #[test]
    fn discovers_repo_and_skips_dependencies() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("repo/.git")).unwrap();
        fs::create_dir_all(root.path().join("node_modules/hidden/.git")).unwrap();
        let result = discover(
            &workspace(root.path()),
            &ScanConfig::default(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(result.repositories.len(), 1);
        assert_eq!(result.repositories[0].name, "repo");
    }

    #[test]
    fn detects_linked_and_bare_repositories() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("linked")).unwrap();
        fs::write(
            root.path().join("linked/.git"),
            "gitdir: ../metadata/worktrees/linked\n",
        )
        .unwrap();
        fs::create_dir_all(root.path().join("bare/objects")).unwrap();
        fs::create_dir_all(root.path().join("bare/refs")).unwrap();
        fs::write(root.path().join("bare/HEAD"), "ref: refs/heads/main\n").unwrap();
        let result = discover(
            &workspace(root.path()),
            &ScanConfig::default(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(result.repositories.len(), 2);
        assert!(
            result
                .repositories
                .iter()
                .any(|repo| repo.worktree_kind == WorktreeKind::Linked)
        );
        assert!(
            result
                .repositories
                .iter()
                .any(|repo| repo.worktree_kind == WorktreeKind::Bare)
        );
    }

    #[test]
    fn nested_repositories_are_opt_in() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("outer/.git")).unwrap();
        fs::create_dir_all(root.path().join("outer/inner/.git")).unwrap();
        let default = discover(
            &workspace(root.path()),
            &ScanConfig::default(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(default.repositories.len(), 1);
        let included = discover(
            &workspace(root.path()),
            &ScanConfig {
                include_nested_repositories: true,
                ..ScanConfig::default()
            },
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(included.repositories.len(), 2);
    }

    #[test]
    fn exclusion_limits_and_cancellation_return_partial_results() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("keep/.git")).unwrap();
        fs::create_dir_all(root.path().join("skip/.git")).unwrap();
        let mut configured = workspace(root.path());
        configured.exclude = vec!["skip/**".into(), "skip".into()];
        let result = discover(
            &configured,
            &ScanConfig {
                maximum_repositories: 1,
                ..ScanConfig::default()
            },
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(result.repositories.len(), 1);
        assert_eq!(result.repositories[0].name, "keep");

        let cancellation = CancellationToken::new();
        cancellation.cancel();
        let cancelled = discover(&configured, &ScanConfig::default(), &cancellation).unwrap();
        assert!(
            cancelled
                .warnings
                .contains(&super::DiscoveryWarning::Cancelled)
        );
    }
}
