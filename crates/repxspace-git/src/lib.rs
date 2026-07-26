use git2::{BranchType, Repository as GitRepository, RepositoryState, Status, StatusOptions};
use repxspace_core::{
    BranchState, BranchSummary, CommitState, CommitSummary, FileChange, FileStatusEntry,
    RemoteFreshness, RemoteState, Repository, RepositoryOperation, RepositorySnapshot,
    SnapshotFreshness, UnpushedState, UpstreamState, WorkingTreeState, WorkingTreeStatus,
    redact_remote_url, sanitize_terminal,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RepositoryOpenError {
    #[error("cannot open repository {path}: {source}")]
    Open { path: PathBuf, source: git2::Error },
}

#[derive(Debug, Error)]
pub enum GitStatusError {
    #[error(transparent)]
    Open(#[from] RepositoryOpenError),
    #[error("Git inspection failed: {0}")]
    Git(#[from] git2::Error),
}

pub fn inspect(
    repository: &Repository,
    maximum_files: usize,
    remote_stale_after: Duration,
) -> Result<RepositorySnapshot, GitStatusError> {
    let mut git =
        GitRepository::open(&repository.path).map_err(|source| RepositoryOpenError::Open {
            path: repository.path.clone(),
            source,
        })?;
    let branch = branch_state(&git)?;
    let upstream = upstream_state(&git, &branch);
    let working_tree = working_tree_status(&git, maximum_files)?;
    let head = head_commit(&git);
    let unpushed = unpushed_state(&git, &branch, &upstream);
    let remote = remote_state(&git, remote_stale_after);
    let branches = branch_summary(&git);
    let operation = operation_state(&git);
    let stash_count = stash_count(&mut git);
    let shallow = git.is_shallow();
    let checked_at = SystemTime::now();

    Ok(RepositorySnapshot {
        repository_id: repository.id,
        branch,
        working_tree,
        upstream,
        remote,
        commits: CommitState { head, unpushed },
        branches,
        operation,
        stash_count,
        shallow,
        checked_at,
        freshness: SnapshotFreshness::Fresh,
        diagnostics: Vec::new(),
    })
}

fn branch_state(git: &GitRepository) -> Result<BranchState, git2::Error> {
    if git.head_detached()? {
        let head = git.head()?.peel_to_commit()?;
        return Ok(BranchState::Detached {
            commit: short_oid(&head.id().to_string()),
        });
    }
    match git.head() {
        Ok(head) => {
            let name = head.shorthand().unwrap_or("HEAD").to_owned();
            let upstream = git
                .find_branch(&name, BranchType::Local)
                .ok()
                .and_then(|branch| branch.upstream().ok())
                .and_then(|branch| branch.name().ok().flatten().map(str::to_owned));
            Ok(BranchState::Named { name, upstream })
        }
        Err(error) if error.code() == git2::ErrorCode::UnbornBranch => {
            let expected_name = git
                .find_reference("HEAD")
                .ok()
                .and_then(|head| head.symbolic_target().ok().flatten().map(str::to_owned))
                .and_then(|name| name.strip_prefix("refs/heads/").map(str::to_owned));
            Ok(BranchState::Unborn { expected_name })
        }
        Err(error) => Err(error),
    }
}

fn upstream_state(git: &GitRepository, branch: &BranchState) -> UpstreamState {
    let BranchState::Named { name, .. } = branch else {
        return UpstreamState::Unknown;
    };
    let Ok(local) = git.find_branch(name, BranchType::Local) else {
        return UpstreamState::Unknown;
    };
    let Ok(upstream) = local.upstream() else {
        let configured = git
            .config()
            .ok()
            .and_then(|config| config.get_string(&format!("branch.{name}.merge")).ok())
            .is_some();
        return if configured {
            UpstreamState::UpstreamMissing
        } else {
            UpstreamState::NoUpstream
        };
    };
    let (Some(local_oid), Some(upstream_oid)) = (local.get().target(), upstream.get().target())
    else {
        return UpstreamState::Unknown;
    };
    match git.graph_ahead_behind(local_oid, upstream_oid) {
        Ok((0, 0)) => UpstreamState::Synced,
        Ok((ahead, 0)) => UpstreamState::Ahead { commits: ahead },
        Ok((0, behind)) => UpstreamState::Behind { commits: behind },
        Ok((ahead, behind)) => UpstreamState::Diverged { ahead, behind },
        Err(_) => UpstreamState::Unknown,
    }
}

fn working_tree_status(
    git: &GitRepository,
    maximum_files: usize,
) -> Result<WorkingTreeStatus, git2::Error> {
    if git.is_bare() {
        let mut unavailable = WorkingTreeStatus::clean();
        unavailable.state = WorkingTreeState::Unavailable;
        return Ok(unavailable);
    }
    let mut options = StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .renames_head_to_index(true)
        .renames_index_to_workdir(true)
        .include_ignored(false);
    let statuses = git.statuses(Some(&mut options))?;
    let mut result = WorkingTreeStatus::clean();
    for entry in statuses.iter() {
        let status = entry.status();
        let index = index_change(status);
        let worktree = worktree_change(status);
        result.staged += usize::from(index != FileChange::None);
        result.modified +=
            usize::from(status.intersects(Status::WT_MODIFIED | Status::INDEX_MODIFIED));
        result.deleted +=
            usize::from(status.intersects(Status::WT_DELETED | Status::INDEX_DELETED));
        result.renamed +=
            usize::from(status.intersects(Status::WT_RENAMED | Status::INDEX_RENAMED));
        result.conflicted += usize::from(status.contains(Status::CONFLICTED));
        result.untracked += usize::from(status.contains(Status::WT_NEW));
        result.ignored += usize::from(status.contains(Status::IGNORED));
        if result.files.len() < maximum_files {
            let delta = entry.head_to_index().or_else(|| entry.index_to_workdir());
            let path = delta
                .as_ref()
                .and_then(|item| item.new_file().path())
                .or_else(|| entry.path().ok().map(Path::new))
                .unwrap_or_else(|| Path::new("<unknown>"));
            let original_path = delta
                .as_ref()
                .and_then(|item| item.old_file().path())
                .filter(|old| *old != path)
                .map(Path::to_path_buf);
            result.files.push(FileStatusEntry {
                path: PathBuf::from(sanitize_terminal(&path.to_string_lossy())),
                original_path,
                index_status: index,
                worktree_status: worktree,
            });
        } else {
            result.files_truncated = true;
        }
    }
    result.state = if result.conflicted > 0 {
        WorkingTreeState::Conflicted
    } else if result.staged > 0
        || result.modified > 0
        || result.deleted > 0
        || result.renamed > 0
        || result.untracked > 0
    {
        WorkingTreeState::Dirty
    } else {
        WorkingTreeState::Clean
    };
    Ok(result)
}

fn index_change(status: Status) -> FileChange {
    if status.contains(Status::CONFLICTED) {
        FileChange::Unmerged
    } else if status.contains(Status::INDEX_NEW) {
        FileChange::Added
    } else if status.contains(Status::INDEX_MODIFIED) {
        FileChange::Modified
    } else if status.contains(Status::INDEX_DELETED) {
        FileChange::Deleted
    } else if status.contains(Status::INDEX_RENAMED) {
        FileChange::Renamed
    } else {
        FileChange::None
    }
}

fn worktree_change(status: Status) -> FileChange {
    if status.contains(Status::CONFLICTED) {
        FileChange::Unmerged
    } else if status.contains(Status::WT_NEW) {
        FileChange::Untracked
    } else if status.contains(Status::WT_MODIFIED) {
        FileChange::Modified
    } else if status.contains(Status::WT_DELETED) {
        FileChange::Deleted
    } else if status.contains(Status::WT_RENAMED) {
        FileChange::Renamed
    } else if status.contains(Status::IGNORED) {
        FileChange::Ignored
    } else {
        FileChange::None
    }
}

fn head_commit(git: &GitRepository) -> Option<CommitSummary> {
    let commit = git.head().ok()?.peel_to_commit().ok()?;
    let oid = commit.id().to_string();
    Some(CommitSummary {
        short_oid: short_oid(&oid),
        oid,
        summary: sanitize_terminal(commit.summary().ok().flatten().unwrap_or("")),
        author: sanitize_terminal(commit.author().name().unwrap_or("unknown")),
        timestamp: git_time(commit.time().seconds()),
    })
}

fn unpushed_state(
    git: &GitRepository,
    branch: &BranchState,
    upstream: &UpstreamState,
) -> UnpushedState {
    let BranchState::Named {
        name,
        upstream: configured_upstream,
    } = branch
    else {
        return UnpushedState::Unknown {
            reason: "current branch has no push target".into(),
        };
    };
    let config = git.config().ok();
    let push_remote = config
        .as_ref()
        .and_then(|config| config.get_string(&format!("branch.{name}.pushRemote")).ok())
        .or_else(|| {
            config
                .as_ref()
                .and_then(|config| config.get_string("remote.pushDefault").ok())
        });
    let target_name = match (push_remote.as_deref(), configured_upstream.as_deref()) {
        (Some(remote), Some(upstream)) if upstream.starts_with(&format!("{remote}/")) => {
            upstream.to_owned()
        }
        (Some(remote), _) => format!("{remote}/{name}"),
        (None, Some(upstream)) => upstream.to_owned(),
        (None, None) => {
            return UnpushedState::Possible {
                count: None,
                reason: "branch has no configured push target".into(),
            };
        }
    };
    let Ok(target) = git.find_reference(&format!("refs/remotes/{target_name}")) else {
        return UnpushedState::Possible {
            count: Some(upstream.ahead_behind().0),
            reason: format!("push target {target_name} has not been fetched"),
        };
    };
    let (Some(head_oid), Some(target_oid)) = (
        git.head().ok().and_then(|head| head.target()),
        target.target(),
    ) else {
        return UnpushedState::Unknown {
            reason: "push target cannot be resolved to commits".into(),
        };
    };
    let Ok((ahead, _)) = git.graph_ahead_behind(head_oid, target_oid) else {
        return UnpushedState::Unknown {
            reason: "push target ancestry is unavailable".into(),
        };
    };
    if ahead == 0 {
        return UnpushedState::None;
    }
    let commits = collect_ahead_commits(git, target_oid, ahead.min(100));
    UnpushedState::Confirmed {
        count: ahead,
        commits,
    }
}

fn collect_ahead_commits(
    git: &GitRepository,
    target: git2::Oid,
    limit: usize,
) -> Vec<CommitSummary> {
    let Ok(mut walk) = git.revwalk() else {
        return Vec::new();
    };
    if walk.push_head().is_err() || walk.hide(target).is_err() {
        return Vec::new();
    }
    walk.take(limit)
        .filter_map(Result::ok)
        .filter_map(|oid| git.find_commit(oid).ok())
        .map(|commit| {
            let oid = commit.id().to_string();
            CommitSummary {
                short_oid: short_oid(&oid),
                oid,
                summary: sanitize_terminal(commit.summary().ok().flatten().unwrap_or("")),
                author: sanitize_terminal(commit.author().name().unwrap_or("unknown")),
                timestamp: git_time(commit.time().seconds()),
            }
        })
        .collect()
}

fn remote_state(git: &GitRepository, stale_after: Duration) -> RemoteState {
    let remotes = git.remotes().ok();
    let names = remotes
        .as_ref()
        .map(|list| {
            list.iter()
                .filter_map(|name| name.ok().flatten())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let primary = names
        .iter()
        .copied()
        .find(|name| *name == "origin")
        .or_else(|| names.first().copied())
        .map(str::to_owned);
    let primary_url = primary
        .as_deref()
        .and_then(|name| git.find_remote(name).ok())
        .and_then(|remote| remote.url().ok().map(redact_remote_url));
    let fetched_at = git
        .path()
        .join("FETCH_HEAD")
        .metadata()
        .ok()
        .and_then(|metadata| metadata.modified().ok());
    let stale = fetched_at.is_none_or(|time| {
        SystemTime::now().duration_since(time).unwrap_or_default() > stale_after
    });
    RemoteState {
        count: names.len(),
        primary,
        primary_url,
        freshness: RemoteFreshness { fetched_at, stale },
    }
}

fn branch_summary(git: &GitRepository) -> BranchSummary {
    let local = git
        .branches(Some(BranchType::Local))
        .map(|branches| branches.filter_map(Result::ok).count())
        .unwrap_or(0);
    let remote = git
        .branches(Some(BranchType::Remote))
        .map(|branches| branches.filter_map(Result::ok).count())
        .unwrap_or(0);
    BranchSummary {
        local,
        remote,
        stale: 0,
    }
}

fn operation_state(git: &GitRepository) -> RepositoryOperation {
    match git.state() {
        RepositoryState::Merge => RepositoryOperation::Merge,
        RepositoryState::Rebase
        | RepositoryState::RebaseInteractive
        | RepositoryState::RebaseMerge => RepositoryOperation::Rebase,
        RepositoryState::CherryPick | RepositoryState::CherryPickSequence => {
            RepositoryOperation::CherryPick
        }
        RepositoryState::Revert | RepositoryState::RevertSequence => RepositoryOperation::Revert,
        RepositoryState::Bisect => RepositoryOperation::Bisect,
        _ => RepositoryOperation::None,
    }
}

fn stash_count(git: &mut GitRepository) -> usize {
    let mut count = 0;
    let _ = git.stash_foreach(|_, _, _| {
        count += 1;
        true
    });
    count
}

fn short_oid(oid: &str) -> String {
    oid.chars().take(8).collect()
}

fn git_time(seconds: i64) -> SystemTime {
    if seconds >= 0 {
        UNIX_EPOCH + Duration::from_secs(seconds.unsigned_abs())
    } else {
        UNIX_EPOCH
    }
}

#[cfg(test)]
mod tests {
    use super::inspect;
    use git2::{Repository as GitRepository, Signature};
    use repxspace_core::{
        BranchState, Repository, RepositoryId, RepositoryMetadata, UnpushedState, WorkingTreeState,
        WorkspaceId, WorktreeKind,
    };
    use std::{fs, path::Path, time::Duration};
    use tempfile::tempdir;
    use uuid::Uuid;

    fn model(path: &Path) -> Repository {
        Repository {
            id: RepositoryId(Uuid::nil()),
            name: "repo".into(),
            path: path.into(),
            workspace: WorkspaceId(Uuid::nil()),
            git_dir: path.join(".git"),
            worktree_kind: WorktreeKind::Main,
            metadata: RepositoryMetadata::default(),
        }
    }

    #[test]
    fn staged_change_is_dirty() {
        let dir = tempdir().unwrap();
        let git = GitRepository::init(dir.path()).unwrap();
        fs::write(dir.path().join("file"), "one").unwrap();
        let mut index = git.index().unwrap();
        index.add_path("file".as_ref()).unwrap();
        index.write().unwrap();
        let tree_oid = index.write_tree().unwrap();
        let tree = git.find_tree(tree_oid).unwrap();
        let signature = Signature::now("Test", "test@example.com").unwrap();
        git.commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
            .unwrap();
        fs::write(dir.path().join("file"), "two").unwrap();
        let mut index = git.index().unwrap();
        index.add_path("file".as_ref()).unwrap();
        index.write().unwrap();
        let repository = model(dir.path());
        let snapshot = inspect(&repository, 500, Duration::from_secs(1)).unwrap();
        assert_eq!(snapshot.working_tree.state, WorkingTreeState::Dirty);
        assert_eq!(snapshot.working_tree.staged, 1);
    }

    #[test]
    fn unborn_and_untracked_states_are_explicit() {
        let dir = tempdir().unwrap();
        GitRepository::init(dir.path()).unwrap();
        fs::write(dir.path().join("new-file"), "content").unwrap();
        let snapshot = inspect(&model(dir.path()), 500, Duration::from_secs(1)).unwrap();
        assert!(matches!(snapshot.branch, BranchState::Unborn { .. }));
        assert_eq!(snapshot.working_tree.untracked, 1);
        assert_eq!(snapshot.working_tree.state, WorkingTreeState::Dirty);
    }

    #[test]
    fn detached_head_is_not_claimed_as_unpushed() {
        let dir = tempdir().unwrap();
        let git = GitRepository::init(dir.path()).unwrap();
        fs::write(dir.path().join("file"), "one").unwrap();
        let mut index = git.index().unwrap();
        index.add_path("file".as_ref()).unwrap();
        let tree_oid = index.write_tree().unwrap();
        let tree = git.find_tree(tree_oid).unwrap();
        let signature = Signature::now("Test", "test@example.com").unwrap();
        let oid = git
            .commit(Some("HEAD"), &signature, &signature, "initial", &tree, &[])
            .unwrap();
        git.set_head_detached(oid).unwrap();
        let snapshot = inspect(&model(dir.path()), 500, Duration::from_secs(1)).unwrap();
        assert!(matches!(snapshot.branch, BranchState::Detached { .. }));
        assert!(matches!(
            snapshot.commits.unpushed,
            UnpushedState::Unknown { .. }
        ));
    }
}
