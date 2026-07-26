use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    time::{Duration, SystemTime},
};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RepositoryId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct WorkspaceId(pub Uuid);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    pub id: RepositoryId,
    pub name: String,
    pub path: PathBuf,
    pub workspace: WorkspaceId,
    pub git_dir: PathBuf,
    pub worktree_kind: WorktreeKind,
    pub metadata: RepositoryMetadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeKind {
    Main,
    Linked,
    Bare,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryMetadata {
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub priority: i32,
    pub lifecycle: RepositoryLifecycle,
    pub default_command: Option<String>,
    pub editor_profile: Option<String>,
}

impl Default for RepositoryMetadata {
    fn default() -> Self {
        Self {
            display_name: None,
            description: None,
            tags: Vec::new(),
            priority: 0,
            lifecycle: RepositoryLifecycle::Active,
            default_command: None,
            editor_profile: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryLifecycle {
    Active,
    Maintenance,
    Experimental,
    Archived,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositorySnapshot {
    pub repository_id: RepositoryId,
    pub branch: BranchState,
    pub working_tree: WorkingTreeStatus,
    pub upstream: UpstreamState,
    pub remote: RemoteState,
    pub commits: CommitState,
    pub branches: BranchSummary,
    pub operation: RepositoryOperation,
    pub stash_count: usize,
    pub shallow: bool,
    pub checked_at: SystemTime,
    pub freshness: SnapshotFreshness,
    pub diagnostics: Vec<DiagnosticFinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkingTreeStatus {
    pub state: WorkingTreeState,
    pub staged: usize,
    pub modified: usize,
    pub deleted: usize,
    pub renamed: usize,
    pub conflicted: usize,
    pub untracked: usize,
    pub ignored: usize,
    pub files: Vec<FileStatusEntry>,
    pub files_truncated: bool,
}

impl WorkingTreeStatus {
    #[must_use]
    pub fn clean() -> Self {
        Self {
            state: WorkingTreeState::Clean,
            staged: 0,
            modified: 0,
            deleted: 0,
            renamed: 0,
            conflicted: 0,
            untracked: 0,
            ignored: 0,
            files: Vec::new(),
            files_truncated: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkingTreeState {
    Clean,
    Dirty,
    Conflicted,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStatusEntry {
    pub path: PathBuf,
    pub original_path: Option<PathBuf>,
    pub index_status: FileChange,
    pub worktree_status: FileChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    None,
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    Unmerged,
    Untracked,
    Ignored,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BranchState {
    Named {
        name: String,
        upstream: Option<String>,
    },
    Detached {
        commit: String,
    },
    Unborn {
        expected_name: Option<String>,
    },
}

impl BranchState {
    #[must_use]
    pub fn display_name(&self) -> &str {
        match self {
            Self::Named { name, .. } => name,
            Self::Detached { commit } => commit,
            Self::Unborn { expected_name } => expected_name.as_deref().unwrap_or("unborn"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpstreamState {
    Synced,
    Ahead { commits: usize },
    Behind { commits: usize },
    Diverged { ahead: usize, behind: usize },
    NoUpstream,
    UpstreamMissing,
    Unknown,
}

impl UpstreamState {
    #[must_use]
    pub const fn ahead_behind(&self) -> (usize, usize) {
        match self {
            Self::Ahead { commits } => (*commits, 0),
            Self::Behind { commits } => (0, *commits),
            Self::Diverged { ahead, behind } => (*ahead, *behind),
            _ => (0, 0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteState {
    pub count: usize,
    pub primary: Option<String>,
    pub primary_url: Option<String>,
    pub freshness: RemoteFreshness,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFreshness {
    pub fetched_at: Option<SystemTime>,
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitState {
    pub head: Option<CommitSummary>,
    pub unpushed: UnpushedState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UnpushedState {
    None,
    Confirmed {
        count: usize,
        commits: Vec<CommitSummary>,
    },
    Possible {
        count: Option<usize>,
        reason: String,
    },
    Unknown {
        reason: String,
    },
}

impl UnpushedState {
    #[must_use]
    pub fn count(&self) -> usize {
        match self {
            Self::Confirmed { count, .. } => *count,
            Self::Possible { count, .. } => count.unwrap_or(0),
            Self::None | Self::Unknown { .. } => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitSummary {
    pub oid: String,
    pub short_oid: String,
    pub summary: String,
    pub author: String,
    pub timestamp: SystemTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BranchSummary {
    pub local: usize,
    pub remote: usize,
    pub stale: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryOperation {
    #[default]
    None,
    Rebase,
    Merge,
    CherryPick,
    Revert,
    Bisect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotFreshness {
    Fresh,
    Stale,
    Partial,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticFinding {
    pub code: String,
    pub severity: DiagnosticSeverity,
    pub confidence: FindingConfidence,
    pub repository: Option<RepositoryId>,
    pub workspace: Option<WorkspaceId>,
    pub path: Option<PathBuf>,
    pub message: String,
    pub explanation: String,
    pub remediation: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Info,
    Warning,
    Error,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingConfidence {
    Confirmed,
    StrongInference,
    Heuristic,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryRecord {
    pub repository: Repository,
    pub workspace_name: String,
    pub snapshot: RepositorySnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StatusSummary {
    pub repositories: usize,
    pub clean: usize,
    pub dirty: usize,
    pub conflicted: usize,
    pub ahead: usize,
    pub behind: usize,
    pub unpushed: usize,
    pub no_upstream: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusReport {
    pub schema_version: u32,
    pub generated_at: DateTime<Utc>,
    pub summary: StatusSummary,
    pub repositories: Vec<RepositoryRecord>,
}

impl StatusReport {
    #[must_use]
    pub fn new(repositories: Vec<RepositoryRecord>) -> Self {
        let mut summary = StatusSummary {
            repositories: repositories.len(),
            ..StatusSummary::default()
        };
        for record in &repositories {
            match record.snapshot.working_tree.state {
                WorkingTreeState::Clean => summary.clean += 1,
                WorkingTreeState::Dirty => summary.dirty += 1,
                WorkingTreeState::Conflicted => summary.conflicted += 1,
                WorkingTreeState::Unavailable => {}
            }
            let (ahead, behind) = record.snapshot.upstream.ahead_behind();
            summary.ahead += usize::from(ahead > 0);
            summary.behind += usize::from(behind > 0);
            summary.unpushed += usize::from(record.snapshot.commits.unpushed.count() > 0);
            summary.no_upstream += usize::from(matches!(
                record.snapshot.upstream,
                UpstreamState::NoUpstream
            ));
        }
        Self {
            schema_version: 1,
            generated_at: Utc::now(),
            summary,
            repositories,
        }
    }
}

#[must_use]
pub fn sanitize_terminal(value: &str) -> String {
    value
        .chars()
        .filter(|character| {
            (*character == '\n' || *character == '\t' || !character.is_control())
                && *character != '\u{1b}'
        })
        .collect()
}

#[must_use]
pub fn redact_remote_url(value: &str) -> String {
    let clean = sanitize_terminal(value);
    if let Some(scheme_end) = clean.find("://") {
        let authority = scheme_end + 3;
        if let Some(at) = clean[authority..].find('@') {
            let host_start = authority + at + 1;
            return format!("{}{}", &clean[..authority], &clean[host_start..]);
        }
    }
    clean
}

#[must_use]
pub fn age(now: SystemTime, then: SystemTime) -> Duration {
    now.duration_since(then).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{redact_remote_url, sanitize_terminal};

    #[test]
    fn removes_credentials_and_terminal_controls() {
        assert_eq!(
            redact_remote_url("https://user:token@example.com/repo.git"),
            "https://example.com/repo.git"
        );
        assert_eq!(sanitize_terminal("safe\u{1b}[31m\r"), "safe[31m");
    }
}
