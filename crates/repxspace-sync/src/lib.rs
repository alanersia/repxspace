use repxspace_command::{CommandError, CommandOutput, CommandSpec, run};
use repxspace_core::{
    BranchState, Repository, RepositoryOperation, RepositorySnapshot, UpstreamState,
    WorkingTreeState,
};
use std::time::Duration;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

const MAX_GIT_OUTPUT: usize = 4 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum FetchError {
    #[error("repository has no remote")]
    NoRemote,
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("fetch failed with exit code {code:?}: {message}")]
    Failed { code: Option<i32>, message: String },
}

#[derive(Debug, Error)]
pub enum PullError {
    #[error("pull blocked: repository has local changes")]
    Dirty,
    #[error("pull blocked: repository is conflicted")]
    Conflicted,
    #[error("pull blocked: Git operation is in progress")]
    OperationInProgress,
    #[error("pull blocked: branch is detached or unborn")]
    UnnamedBranch,
    #[error("pull blocked: branch has no valid upstream")]
    NoUpstream,
    #[error("pull blocked: branch is diverged or not strictly behind")]
    NotBehindOnly,
    #[error("pull blocked: remote data is stale")]
    StaleRemoteData,
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error("pull failed with exit code {code:?}: {message}")]
    Failed { code: Option<i32>, message: String },
}

pub async fn fetch(
    repository: &Repository,
    remote: Option<&str>,
    prune: bool,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<CommandOutput, FetchError> {
    let remote = remote.ok_or(FetchError::NoRemote)?;
    let mut argv = vec!["git".into(), "fetch".into(), remote.into()];
    if prune {
        argv.push("--prune".into());
    }
    let output = run(
        &CommandSpec {
            argv,
            cwd: repository.path.clone(),
            timeout,
            output_limit: MAX_GIT_OUTPUT,
        },
        cancellation,
    )
    .await?;
    if output.exit_code == Some(0) {
        Ok(output)
    } else {
        Err(FetchError::Failed {
            code: output.exit_code,
            message: "Git fetch failed; run Git directly for credential-safe details".into(),
        })
    }
}

pub fn validate_pull(snapshot: &RepositorySnapshot) -> Result<(), PullError> {
    match snapshot.working_tree.state {
        WorkingTreeState::Conflicted => return Err(PullError::Conflicted),
        WorkingTreeState::Dirty => return Err(PullError::Dirty),
        WorkingTreeState::Unavailable => return Err(PullError::Dirty),
        WorkingTreeState::Clean => {}
    }
    if snapshot.operation != RepositoryOperation::None {
        return Err(PullError::OperationInProgress);
    }
    if !matches!(snapshot.branch, BranchState::Named { .. }) {
        return Err(PullError::UnnamedBranch);
    }
    match snapshot.upstream {
        UpstreamState::Behind { .. } => {}
        UpstreamState::NoUpstream | UpstreamState::UpstreamMissing | UpstreamState::Unknown => {
            return Err(PullError::NoUpstream);
        }
        UpstreamState::Synced | UpstreamState::Ahead { .. } | UpstreamState::Diverged { .. } => {
            return Err(PullError::NotBehindOnly);
        }
    }
    if snapshot.remote.freshness.stale {
        return Err(PullError::StaleRemoteData);
    }
    Ok(())
}

pub async fn pull_ff_only(
    repository: &Repository,
    snapshot: &RepositorySnapshot,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<CommandOutput, PullError> {
    validate_pull(snapshot)?;
    let output = run(
        &CommandSpec {
            argv: vec!["git".into(), "pull".into(), "--ff-only".into()],
            cwd: repository.path.clone(),
            timeout,
            output_limit: MAX_GIT_OUTPUT,
        },
        cancellation,
    )
    .await?;
    if output.exit_code == Some(0) {
        Ok(output)
    } else {
        Err(PullError::Failed {
            code: output.exit_code,
            message: "Git pull failed; run Git directly for credential-safe details".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{PullError, validate_pull};
    use repxspace_core::*;
    use std::time::SystemTime;
    use uuid::Uuid;

    fn safe_snapshot() -> RepositorySnapshot {
        RepositorySnapshot {
            repository_id: RepositoryId(Uuid::nil()),
            branch: BranchState::Named {
                name: "main".into(),
                upstream: Some("origin/main".into()),
            },
            working_tree: WorkingTreeStatus::clean(),
            upstream: UpstreamState::Behind { commits: 1 },
            remote: RemoteState {
                count: 1,
                primary: Some("origin".into()),
                primary_url: None,
                freshness: RemoteFreshness {
                    fetched_at: Some(SystemTime::now()),
                    stale: false,
                },
            },
            commits: CommitState {
                head: None,
                unpushed: UnpushedState::None,
            },
            branches: BranchSummary::default(),
            operation: RepositoryOperation::None,
            stash_count: 0,
            shallow: false,
            checked_at: SystemTime::now(),
            freshness: SnapshotFreshness::Fresh,
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn dirty_pull_is_blocked_before_execution() {
        let mut snapshot = safe_snapshot();
        snapshot.working_tree.state = WorkingTreeState::Dirty;
        assert!(matches!(validate_pull(&snapshot), Err(PullError::Dirty)));
    }

    #[test]
    fn divergence_operation_and_stale_data_block_pull() {
        let mut snapshot = safe_snapshot();
        snapshot.upstream = UpstreamState::Diverged {
            ahead: 1,
            behind: 1,
        };
        assert!(matches!(
            validate_pull(&snapshot),
            Err(PullError::NotBehindOnly)
        ));

        snapshot = safe_snapshot();
        snapshot.operation = RepositoryOperation::Rebase;
        assert!(matches!(
            validate_pull(&snapshot),
            Err(PullError::OperationInProgress)
        ));

        snapshot = safe_snapshot();
        snapshot.remote.freshness.stale = true;
        assert!(matches!(
            validate_pull(&snapshot),
            Err(PullError::StaleRemoteData)
        ));
    }
}
