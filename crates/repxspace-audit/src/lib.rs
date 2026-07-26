use repxspace_core::{
    DiagnosticFinding, DiagnosticSeverity, FindingConfidence, RepositoryRecord, UnpushedState,
    UpstreamState, WorkingTreeState,
};

#[must_use]
pub fn inspect(record: &RepositoryRecord) -> Vec<DiagnosticFinding> {
    let mut findings = Vec::new();
    let mut add = |code: &str, severity: DiagnosticSeverity, message: &str| {
        findings.push(DiagnosticFinding {
            code: code.into(),
            severity,
            confidence: FindingConfidence::Confirmed,
            repository: Some(record.repository.id),
            workspace: Some(record.repository.workspace),
            path: Some(record.repository.path.clone()),
            message: message.into(),
            explanation: message.into(),
            remediation: Vec::new(),
        });
    };
    match record.snapshot.working_tree.state {
        WorkingTreeState::Dirty => add(
            "STATUS001_DIRTY",
            DiagnosticSeverity::Warning,
            "repository has local changes",
        ),
        WorkingTreeState::Conflicted => add(
            "STATUS002_CONFLICTED",
            DiagnosticSeverity::Error,
            "repository has conflicts",
        ),
        _ => {}
    }
    match record.snapshot.upstream {
        UpstreamState::Ahead { .. } => add(
            "SYNC001_AHEAD",
            DiagnosticSeverity::Warning,
            "branch is ahead of upstream",
        ),
        UpstreamState::Behind { .. } => add(
            "SYNC002_BEHIND",
            DiagnosticSeverity::Warning,
            "branch is behind upstream",
        ),
        UpstreamState::Diverged { .. } => add(
            "SYNC003_DIVERGED",
            DiagnosticSeverity::Error,
            "branch has diverged",
        ),
        UpstreamState::NoUpstream => add(
            "SYNC004_NO_UPSTREAM",
            DiagnosticSeverity::Warning,
            "branch has no upstream",
        ),
        UpstreamState::UpstreamMissing => add(
            "SYNC005_UPSTREAM_MISSING",
            DiagnosticSeverity::Warning,
            "configured upstream is missing",
        ),
        _ => {}
    }
    if matches!(
        record.snapshot.commits.unpushed,
        UnpushedState::Confirmed { .. }
    ) {
        add(
            "SYNC006_UNPUSHED_COMMITS",
            DiagnosticSeverity::Warning,
            "repository has unpushed commits",
        );
    }
    if record.snapshot.remote.count == 0 {
        add(
            "REMOTE001_NO_REMOTE",
            DiagnosticSeverity::Info,
            "repository has no remote",
        );
    }
    if record.snapshot.remote.freshness.stale {
        add(
            "SYNC007_STALE_REMOTE_DATA",
            DiagnosticSeverity::Info,
            "remote-known state is stale",
        );
    }
    findings
}
