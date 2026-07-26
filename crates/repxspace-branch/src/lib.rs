use chrono::{DateTime, Utc};
use git2::{BranchType, Repository as GitRepository};
use repxspace_core::sanitize_terminal;
use std::{path::Path, time::Duration};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BranchError {
    #[error("cannot inspect branches: {0}")]
    Git(#[from] git2::Error),
}

#[derive(Debug, Clone)]
pub struct BranchInfo {
    pub name: String,
    pub checked_out: bool,
    pub last_commit: DateTime<Utc>,
    pub upstream: Option<String>,
    pub ahead: Option<usize>,
    pub behind: Option<usize>,
    pub stale: bool,
    pub protected: bool,
    pub unpublished: bool,
}

pub fn analyze(
    path: &Path,
    stale_after: Duration,
    protected_names: &[String],
) -> Result<Vec<BranchInfo>, BranchError> {
    let git = GitRepository::open(path)?;
    let now = Utc::now().timestamp();
    let mut result = Vec::new();
    for branch in git.branches(Some(BranchType::Local))? {
        let (branch, _) = branch?;
        let name = sanitize_terminal(branch.name()?.unwrap_or("<invalid>"));
        let commit = branch.get().peel_to_commit()?;
        let upstream = branch.upstream().ok();
        let upstream_name = upstream
            .as_ref()
            .and_then(|item| item.name().ok().flatten())
            .map(sanitize_terminal);
        let counts = upstream
            .as_ref()
            .and_then(|item| item.get().target())
            .and_then(|upstream_oid| {
                branch
                    .get()
                    .target()
                    .and_then(|local_oid| git.graph_ahead_behind(local_oid, upstream_oid).ok())
            });
        let age_seconds = now.saturating_sub(commit.time().seconds()).unsigned_abs();
        let protected = protected_names.iter().any(|pattern| {
            pattern
                .strip_suffix("/*")
                .map_or(name == *pattern, |prefix| {
                    name.starts_with(&format!("{prefix}/"))
                })
        });
        result.push(BranchInfo {
            name,
            checked_out: branch.is_head(),
            last_commit: DateTime::from_timestamp(commit.time().seconds(), 0)
                .unwrap_or(DateTime::UNIX_EPOCH),
            upstream: upstream_name,
            ahead: counts.map(|counts| counts.0),
            behind: counts.map(|counts| counts.1),
            stale: !protected && age_seconds > stale_after.as_secs(),
            protected,
            unpublished: upstream.is_none() || counts.is_some_and(|counts| counts.0 > 0),
        });
    }
    result.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(result)
}
