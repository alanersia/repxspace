use repxspace_core::{
    RepositoryRecord, RepositorySnapshot, UnpushedState, UpstreamState, WorkingTreeState,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Clean,
    Dirty,
    Conflicted,
    Ahead,
    Behind,
    Diverged,
    Unpushed,
    NoUpstream,
    Archived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Workspace,
    DirtySeverity,
    Ahead,
    Behind,
    Unpushed,
    LastCommit,
    Priority,
    Path,
}

#[must_use]
pub fn apply(
    records: &[RepositoryRecord],
    workspace: Option<&str>,
    query: Option<&str>,
    filter: Filter,
    sort: Sort,
) -> Vec<RepositoryRecord> {
    let query = query.map(str::to_lowercase);
    let mut selected = records
        .iter()
        .filter(|record| workspace.is_none_or(|name| record.workspace_name == name))
        .filter(|record| matches_filter(record, filter))
        .filter(|record| {
            query.as_ref().is_none_or(|query| {
                searchable(record)
                    .iter()
                    .any(|value| value.to_lowercase().contains(query))
            })
        })
        .cloned()
        .collect::<Vec<_>>();
    selected.sort_by(|left, right| compare(left, right, sort));
    selected
}

fn matches_filter(record: &RepositoryRecord, filter: Filter) -> bool {
    let snapshot = &record.snapshot;
    match filter {
        Filter::All => true,
        Filter::Clean => snapshot.working_tree.state == WorkingTreeState::Clean,
        Filter::Dirty => matches!(
            snapshot.working_tree.state,
            WorkingTreeState::Dirty | WorkingTreeState::Conflicted
        ),
        Filter::Conflicted => snapshot.working_tree.state == WorkingTreeState::Conflicted,
        Filter::Ahead => snapshot.upstream.ahead_behind().0 > 0,
        Filter::Behind => snapshot.upstream.ahead_behind().1 > 0,
        Filter::Diverged => matches!(snapshot.upstream, UpstreamState::Diverged { .. }),
        Filter::Unpushed => {
            !matches!(snapshot.commits.unpushed, UnpushedState::None)
                && snapshot.commits.unpushed.count() > 0
        }
        Filter::NoUpstream => matches!(
            snapshot.upstream,
            UpstreamState::NoUpstream | UpstreamState::UpstreamMissing
        ),
        Filter::Archived => matches!(
            record.repository.metadata.lifecycle,
            repxspace_core::RepositoryLifecycle::Archived
        ),
    }
}

fn searchable(record: &RepositoryRecord) -> Vec<&str> {
    let mut values = vec![
        record.repository.name.as_str(),
        record.workspace_name.as_str(),
        record.snapshot.branch.display_name(),
    ];
    if let Some(value) = record.repository.path.to_str() {
        values.push(value);
    }
    if let Some(value) = record.snapshot.remote.primary.as_deref() {
        values.push(value);
    }
    if let Some(value) = record.snapshot.remote.primary_url.as_deref() {
        values.push(value);
    }
    if let Some(value) = record
        .snapshot
        .commits
        .head
        .as_ref()
        .map(|commit| commit.summary.as_str())
    {
        values.push(value);
    }
    values.extend(record.repository.metadata.tags.iter().map(String::as_str));
    values
}

fn compare(left: &RepositoryRecord, right: &RepositoryRecord, sort: Sort) -> std::cmp::Ordering {
    match sort {
        Sort::Name => left.repository.name.cmp(&right.repository.name),
        Sort::Workspace => left.workspace_name.cmp(&right.workspace_name),
        Sort::DirtySeverity => severity(&right.snapshot).cmp(&severity(&left.snapshot)),
        Sort::Ahead => right
            .snapshot
            .upstream
            .ahead_behind()
            .0
            .cmp(&left.snapshot.upstream.ahead_behind().0),
        Sort::Behind => right
            .snapshot
            .upstream
            .ahead_behind()
            .1
            .cmp(&left.snapshot.upstream.ahead_behind().1),
        Sort::Unpushed => right
            .snapshot
            .commits
            .unpushed
            .count()
            .cmp(&left.snapshot.commits.unpushed.count()),
        Sort::LastCommit => right
            .snapshot
            .commits
            .head
            .as_ref()
            .map(|commit| commit.timestamp)
            .cmp(
                &left
                    .snapshot
                    .commits
                    .head
                    .as_ref()
                    .map(|commit| commit.timestamp),
            ),
        Sort::Priority => right
            .repository
            .metadata
            .priority
            .cmp(&left.repository.metadata.priority),
        Sort::Path => left.repository.path.cmp(&right.repository.path),
    }
}

fn severity(snapshot: &RepositorySnapshot) -> u8 {
    match snapshot.working_tree.state {
        WorkingTreeState::Conflicted => 3,
        WorkingTreeState::Dirty => 2,
        WorkingTreeState::Clean => 1,
        WorkingTreeState::Unavailable => 0,
    }
}
