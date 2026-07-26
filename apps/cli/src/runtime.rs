use anyhow::{Context, Result, bail};
use repxspace_config::{Config, ProjectConfig, expand_home};
use repxspace_core::{
    Repository, RepositoryLifecycle, RepositoryRecord, StatusReport, WorkingTreeState,
};
use repxspace_discovery::{discover, explicit_repository};
use repxspace_status::inspect_all;
use repxspace_workspace::{Filter, Sort, apply};
use std::{collections::HashMap, path::Path};
use tokio_util::sync::CancellationToken;

pub async fn collect(config: &Config) -> Result<Vec<RepositoryRecord>> {
    let cancellation = CancellationToken::new();
    let mut repositories = Vec::new();
    let mut workspace_names = HashMap::new();
    for workspace in &config.workspaces {
        match discover(workspace, &config.scan, &cancellation) {
            Ok(result) => {
                for repository in result.repositories {
                    workspace_names.insert(repository.workspace, workspace.name.clone());
                    repositories.push(repository);
                }
                for warning in result.warnings {
                    eprintln!("scan warning in {}: {warning:?}", workspace.name);
                }
            }
            Err(error) => eprintln!("scan failed for {}: {error}", workspace.name),
        }
    }
    for project in &config.projects {
        let Some(workspace) = config
            .workspaces
            .iter()
            .find(|workspace| workspace.name == project.workspace)
        else {
            continue;
        };
        let project_path = expand_home(&project.path)?;
        if repositories.iter().any(|repository| {
            project_path
                .canonicalize()
                .is_ok_and(|path| path == repository.path)
        }) {
            continue;
        }
        match explicit_repository(&project_path, &workspace.name, &workspace.path) {
            Ok(repository) => {
                workspace_names.insert(repository.workspace, workspace.name.clone());
                repositories.push(repository);
            }
            Err(error) => eprintln!("explicit repository {}: {error}", project_path.display()),
        }
    }
    apply_project_metadata(config, &mut repositories)?;
    repositories.sort_by(|left, right| left.path.cmp(&right.path));
    repositories.dedup_by(|left, right| left.path == right.path);

    let inspected = inspect_all(
        repositories,
        config.status.maximum_files_per_repository,
        config.status.maximum_workers,
    )
    .await;
    let mut records = Vec::new();
    for (repository, snapshot) in inspected {
        match snapshot {
            Ok(snapshot) => records.push(RepositoryRecord {
                workspace_name: workspace_names
                    .get(&repository.workspace)
                    .cloned()
                    .unwrap_or_else(|| "explicit".into()),
                repository,
                snapshot,
            }),
            Err(error) => eprintln!("{}: {error}", repository.path.display()),
        }
    }
    Ok(records)
}

fn apply_project_metadata(config: &Config, repositories: &mut [Repository]) -> Result<()> {
    for project in &config.projects {
        let project_path = expand_home(&project.path)?;
        let canonical = project_path.canonicalize().unwrap_or(project_path);
        if let Some(repository) = repositories.iter_mut().find(|repo| repo.path == canonical) {
            repository.metadata.display_name = project.display_name.clone();
            repository.metadata.tags = project.tags.clone();
            repository.metadata.priority = project.priority;
            repository.metadata.lifecycle = lifecycle(project);
        }
    }
    Ok(())
}

fn lifecycle(project: &ProjectConfig) -> RepositoryLifecycle {
    match project.lifecycle.as_deref() {
        Some("maintenance") => RepositoryLifecycle::Maintenance,
        Some("experimental") => RepositoryLifecycle::Experimental,
        Some("archived") => RepositoryLifecycle::Archived,
        _ => RepositoryLifecycle::Active,
    }
}

pub fn select<'a>(records: &'a [RepositoryRecord], selector: &str) -> Result<&'a RepositoryRecord> {
    if let Some(record) = records
        .iter()
        .find(|record| record.repository.path == Path::new(selector))
    {
        return Ok(record);
    }
    let matches = records
        .iter()
        .filter(|record| {
            record.repository.name == selector
                || record.repository.metadata.display_name.as_deref() == Some(selector)
                || record.repository.id.0.to_string() == selector
        })
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [record] => Ok(*record),
        [] => bail!("repository not found: {selector}"),
        _ => bail!("repository selector is ambiguous: {selector}"),
    }
}

pub fn filter_status(
    records: &[RepositoryRecord],
    workspace: Option<&str>,
    dirty: bool,
    unpushed: bool,
) -> StatusReport {
    let filter = if dirty {
        Filter::Dirty
    } else if unpushed {
        Filter::Unpushed
    } else {
        Filter::All
    };
    StatusReport::new(apply(records, workspace, None, filter, Sort::Name))
}

pub fn is_dirty(record: &RepositoryRecord) -> bool {
    matches!(
        record.snapshot.working_tree.state,
        WorkingTreeState::Dirty | WorkingTreeState::Conflicted
    )
}

pub fn config_text(config: &Config) -> Result<String> {
    toml::to_string_pretty(config).context("failed to render configuration")
}
