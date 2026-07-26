use crate::{
    args::{
        Cli, Command, ConfigCommand, FetchArgs, OutputFormat, RepositoryCommand, RunArgs, ScanArgs,
        StatusArgs, WorkspaceCommand,
    },
    runtime,
    terminal::confirm,
};
use anyhow::{Context, Result, bail};
use clap::CommandFactory;
use repxspace_audit as audit;
use repxspace_branch::analyze;
use repxspace_cache::Cache;
use repxspace_command::{CommandSpec, detected, run as run_project};
use repxspace_config::{
    Config, ProjectConfig, WorkspaceConfig, cache_path, config_path, expand_home, load, save,
    validate,
};
use repxspace_core::{
    BranchState, RepositoryRecord, StatusReport, UnpushedState, UpstreamState, WorkingTreeState,
    age,
};
use repxspace_discovery::discover;
use repxspace_sync::{fetch, pull_ff_only};
use std::{
    env, io,
    path::{Path, PathBuf},
    process::Command as ProcessCommand,
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{sync::Semaphore, task::JoinSet};
use tokio_util::sync::CancellationToken;

pub async fn run(cli: Cli) -> Result<()> {
    if let Some(Command::Completions { shell }) = cli.command {
        let mut command = Cli::command();
        clap_complete::generate(shell, &mut command, "repxspace", &mut io::stdout());
        return Ok(());
    }
    let mut config = load(cli.config.as_deref())?;
    match cli.command {
        None => {
            let mut initial = cache_path()
                .and_then(|path| repxspace_cache::load(&path).ok().flatten())
                .map_or_else(Vec::new, |cache| cache.repositories);
            if cli.privacy {
                apply_privacy(&mut initial);
            }
            let (sender, receiver) = std::sync::mpsc::channel();
            let worker_config = config.clone();
            let privacy = cli.privacy;
            tokio::spawn(async move {
                if let Ok(mut records) = runtime::collect(&worker_config).await {
                    if let Some(path) = cache_path() {
                        let _ = repxspace_cache::save(&path, &Cache::new(records.clone()));
                    }
                    if privacy {
                        apply_privacy(&mut records);
                    }
                    let _ = sender.send(records);
                }
            });
            repxspace_tui::run_with_updates(initial, receiver)?;
        }
        Some(Command::Scan(args)) => scan(args, &config).await?,
        Some(Command::Status(args)) => status(args, &config, cli.privacy).await?,
        Some(Command::Inspect { repository }) | Some(Command::Refresh { repository }) => {
            let mut records = runtime::collect(&config).await?;
            if cli.privacy {
                apply_privacy(&mut records);
            }
            inspect(&records, &repository)?;
        }
        Some(Command::Fetch(args)) => fetch_command(args, &config, cli.yes).await?,
        Some(Command::Pull { repository }) => {
            pull_command(&repository, &config, cli.yes).await?;
        }
        Some(Command::Branches { repository }) => branches(&repository, &config).await?,
        Some(Command::Run(args)) => run_command(args, &config, cli.yes).await?,
        Some(Command::Open { repository }) => {
            open_program(&repository, &config, false).await?;
        }
        Some(Command::Terminal { repository }) => {
            open_program(&repository, &config, true).await?;
        }
        Some(Command::Workspace(args)) => {
            workspace_command(args.command, &mut config, cli.config.as_deref(), cli.yes)?;
        }
        Some(Command::Repository(args)) => {
            repository_command(args.command, &mut config, cli.config.as_deref())?;
        }
        Some(Command::Diagnostics) => diagnostics(&config, cli.privacy).await?,
        Some(Command::Doctor) => doctor(&config, cli.config.as_deref()).await?,
        Some(Command::Config(args)) => {
            config_command(args.command, &config, cli.config.as_deref())?
        }
        Some(Command::Completions { .. }) => unreachable!(),
    }
    Ok(())
}

async fn scan(args: ScanArgs, config: &Config) -> Result<()> {
    if let Some(path) = args.path {
        let workspace = WorkspaceConfig {
            name: "preview".into(),
            path,
            max_depth: None,
            include: vec!["**".into()],
            exclude: Vec::new(),
            tags: Vec::new(),
            archived: false,
        };
        let result = discover(&workspace, &config.scan, &CancellationToken::new())?;
        for repository in result.repositories {
            println!("{}", repository.path.display());
        }
        for warning in result.warnings {
            eprintln!("warning: {warning:?}");
        }
        return Ok(());
    }
    for record in runtime::collect(config).await? {
        println!("{}", record.repository.path.display());
    }
    Ok(())
}

async fn status(args: StatusArgs, config: &Config, privacy: bool) -> Result<()> {
    let mut records = runtime::collect(config).await?;
    if privacy {
        apply_privacy(&mut records);
    }
    let report = runtime::filter_status(
        &records,
        args.workspace.as_deref(),
        args.dirty,
        args.unpushed,
    );
    match args.format {
        OutputFormat::Terminal => print_terminal(&report),
        OutputFormat::Json => println!("{}", serde_json::to_string_pretty(&report)?),
        OutputFormat::Csv => print_csv(&report)?,
    }
    Ok(())
}

fn print_terminal(report: &StatusReport) {
    println!(
        "{:<18} {:<24} {:<18} {:<18} SYNC",
        "WORKSPACE", "REPOSITORY", "BRANCH", "STATUS"
    );
    for record in &report.repositories {
        println!(
            "{:<18} {:<24} {:<18} {:<18} {}",
            truncate(&record.workspace_name, 17),
            truncate(&record.repository.name, 23),
            truncate(record.snapshot.branch.display_name(), 17),
            status_text(record),
            sync_text(record)
        );
    }
    let summary = &report.summary;
    println!(
        "\n{} repositories · {} dirty · {} conflicted · {} ahead · {} behind · {} unpushed · {} without upstream",
        summary.repositories,
        summary.dirty,
        summary.conflicted,
        summary.ahead,
        summary.behind,
        summary.unpushed,
        summary.no_upstream
    );
}

fn print_csv(report: &StatusReport) -> Result<()> {
    let mut writer = csv::Writer::from_writer(io::stdout());
    writer.write_record([
        "schema_version",
        "workspace",
        "repository",
        "path",
        "branch",
        "working_tree",
        "staged",
        "modified",
        "untracked",
        "conflicted",
        "ahead",
        "behind",
        "unpushed",
        "upstream",
        "remote",
    ])?;
    for record in &report.repositories {
        let (ahead, behind) = record.snapshot.upstream.ahead_behind();
        writer.write_record([
            "1".into(),
            record.workspace_name.clone(),
            record.repository.name.clone(),
            record.repository.path.to_string_lossy().into_owned(),
            record.snapshot.branch.display_name().into(),
            format!("{:?}", record.snapshot.working_tree.state).to_lowercase(),
            record.snapshot.working_tree.staged.to_string(),
            record.snapshot.working_tree.modified.to_string(),
            record.snapshot.working_tree.untracked.to_string(),
            record.snapshot.working_tree.conflicted.to_string(),
            ahead.to_string(),
            behind.to_string(),
            record.snapshot.commits.unpushed.count().to_string(),
            match &record.snapshot.branch {
                BranchState::Named { upstream, .. } => upstream.clone().unwrap_or_default(),
                _ => String::new(),
            },
            record
                .snapshot
                .remote
                .primary_url
                .clone()
                .unwrap_or_default(),
        ])?;
    }
    writer.flush()?;
    Ok(())
}

fn inspect(records: &[RepositoryRecord], selector: &str) -> Result<()> {
    let record = runtime::select(records, selector)?;
    let snapshot = &record.snapshot;
    println!("Repository: {}", record.repository.name);
    println!("Path: {}", record.repository.path.display());
    println!("Workspace: {}", record.workspace_name);
    println!("Branch: {}", snapshot.branch.display_name());
    println!("Status: {}", status_text(record));
    println!("Sync: {}", sync_text(record));
    println!("Stash count: {}", snapshot.stash_count);
    println!("Operation: {:?}", snapshot.operation);
    println!(
        "Remote: {}",
        snapshot.remote.primary_url.as_deref().unwrap_or("none")
    );
    println!("Changed files:");
    for file in &snapshot.working_tree.files {
        println!(
            "  {:?}/{:?} {}",
            file.index_status,
            file.worktree_status,
            file.path.display()
        );
    }
    if snapshot.working_tree.files_truncated {
        println!("  … file list truncated");
    }
    Ok(())
}

async fn fetch_command(args: FetchArgs, config: &Config, yes: bool) -> Result<()> {
    let records = runtime::collect(config).await?;
    let mut selected = if let Some(repository) = args.repository.as_deref() {
        vec![runtime::select(&records, repository)?.clone()]
    } else {
        records
            .into_iter()
            .filter(|record| {
                args.all
                    || args
                        .workspace
                        .as_deref()
                        .is_some_and(|workspace| record.workspace_name == workspace)
            })
            .collect::<Vec<_>>()
    };
    if args.dirty_only {
        selected.retain(runtime::is_dirty);
    }
    if selected.is_empty() {
        bail!("fetch scope is empty; specify a repository, --workspace, --dirty-only, or --all");
    }
    println!("Fetch {} repositories?", selected.len());
    for record in &selected {
        println!(
            "  {} ({})",
            record.repository.name,
            record
                .snapshot
                .remote
                .primary
                .as_deref()
                .unwrap_or("no remote")
        );
    }
    confirm(
        "Fetch uses existing Git credentials and does not prune unless requested.",
        yes,
    )?;
    let timeout = Duration::from_secs(config.sync.fetch_timeout_seconds);
    let semaphore = Arc::new(Semaphore::new(config.sync.fetch_concurrency));
    let mut tasks = JoinSet::new();
    for record in selected {
        let semaphore = Arc::clone(&semaphore);
        let prune = args.prune;
        tasks.spawn(async move {
            let _permit = semaphore.acquire_owned().await.expect("semaphore open");
            let name = record.repository.name.clone();
            let result = fetch(
                &record.repository,
                record.snapshot.remote.primary.as_deref(),
                prune,
                timeout,
                &CancellationToken::new(),
            )
            .await;
            (name, result)
        });
    }
    while let Some(result) = tasks.join_next().await {
        let (name, result) = result?;
        match result {
            Ok(_) => println!("✓ {name}"),
            Err(error) => eprintln!("! {name}: {error}"),
        }
    }
    Ok(())
}

async fn pull_command(selector: &str, config: &Config, yes: bool) -> Result<()> {
    let records = runtime::collect(config).await?;
    let record = runtime::select(&records, selector)?;
    repxspace_sync::validate_pull(&record.snapshot)?;
    let (_, behind) = record.snapshot.upstream.ahead_behind();
    confirm(
        &format!(
            "Pull {} from {} (behind {behind}) using fast-forward-only mode?",
            record.repository.name,
            match &record.snapshot.branch {
                BranchState::Named { upstream, .. } =>
                    upstream.as_deref().unwrap_or("unknown upstream"),
                _ => "unknown upstream",
            }
        ),
        yes,
    )?;
    pull_ff_only(
        &record.repository,
        &record.snapshot,
        Duration::from_secs(config.sync.fetch_timeout_seconds),
        &CancellationToken::new(),
    )
    .await?;
    println!("✓ pulled {}", record.repository.name);
    Ok(())
}

async fn branches(selector: &str, config: &Config) -> Result<()> {
    let records = runtime::collect(config).await?;
    let record = runtime::select(&records, selector)?;
    let branches = analyze(
        &record.repository.path,
        Duration::from_secs(config.branches.stale_after_days * 86_400),
        &config.branches.protected_names,
    )?;
    println!("BRANCH\tUPSTREAM\tAHEAD\tBEHIND\tFLAGS");
    for branch in branches {
        let mut flags = Vec::new();
        if branch.checked_out {
            flags.push("checked-out");
        }
        if branch.stale {
            flags.push("stale");
        }
        if branch.protected {
            flags.push("protected");
        }
        if branch.unpublished {
            flags.push("unpublished");
        }
        println!(
            "{}\t{}\t{}\t{}\t{}",
            branch.name,
            branch.upstream.as_deref().unwrap_or("-"),
            branch.ahead.map_or("-".into(), |value| value.to_string()),
            branch.behind.map_or("-".into(), |value| value.to_string()),
            flags.join(",")
        );
    }
    Ok(())
}

async fn run_command(args: RunArgs, config: &Config, yes: bool) -> Result<()> {
    if !config.commands.allow_execution {
        bail!("project command execution is disabled");
    }
    let definition = config
        .command
        .iter()
        .find(|command| command.name == args.command)
        .context("configured command not found")?
        .clone();
    let records = runtime::collect(config).await?;
    let selected = if let Some(repository) = args.repository.as_deref() {
        vec![runtime::select(&records, repository)?.clone()]
    } else if let Some(workspace) = args.workspace.as_deref() {
        records
            .into_iter()
            .filter(|record| record.workspace_name == workspace)
            .collect()
    } else {
        bail!("specify a repository or --workspace");
    };
    let detected_records = selected
        .into_iter()
        .filter(|record| {
            detected(
                &CommandSpec {
                    argv: definition.command.clone(),
                    cwd: record.repository.path.clone(),
                    timeout: Duration::from_secs(config.commands.timeout_seconds),
                    output_limit: 4 * 1024 * 1024,
                },
                &definition.detect,
            ) && !matches!(
                record.repository.metadata.lifecycle,
                repxspace_core::RepositoryLifecycle::Archived
            )
        })
        .collect::<Vec<_>>();
    if detected_records.is_empty() {
        bail!("no repositories match command detection");
    }
    println!(
        "Run `{}` in {} repositories?",
        args.command,
        detected_records.len()
    );
    for record in &detected_records {
        println!("  {}", record.repository.name);
    }
    if config.commands.require_confirmation {
        confirm(
            "Project commands run with structured arguments in each repository root.",
            yes,
        )?;
    }
    let workers = args
        .jobs
        .unwrap_or(config.commands.maximum_concurrency)
        .clamp(1, config.commands.maximum_concurrency);
    let semaphore = Arc::new(Semaphore::new(workers));
    let mut tasks = JoinSet::new();
    for record in detected_records {
        let permit = Arc::clone(&semaphore);
        let argv = definition.command.clone();
        let timeout = Duration::from_secs(config.commands.timeout_seconds);
        tasks.spawn(async move {
            let _permit = permit.acquire_owned().await.expect("semaphore open");
            let name = record.repository.name.clone();
            let result = run_project(
                &CommandSpec {
                    argv,
                    cwd: record.repository.path,
                    timeout,
                    output_limit: 4 * 1024 * 1024,
                },
                &CancellationToken::new(),
            )
            .await;
            (name, result)
        });
    }
    while let Some(result) = tasks.join_next().await {
        let (name, result) = result?;
        match result {
            Ok(output) if output.exit_code == Some(0) => println!("✓ {name}"),
            Ok(output) => eprintln!("! {name}: {}", output.stderr),
            Err(error) => eprintln!("! {name}: {error}"),
        }
    }
    Ok(())
}

async fn open_program(selector: &str, config: &Config, terminal: bool) -> Result<()> {
    let records = runtime::collect(config).await?;
    let record = runtime::select(&records, selector)?;
    let program = if terminal {
        config.terminal.as_ref().context("no terminal configured")?
    } else {
        config.editor.as_ref().context("no editor configured")?
    };
    repxspace_editor::open(
        &program.command,
        &record.repository.path,
        &record.repository.name,
        &record.workspace_name,
    )?;
    Ok(())
}

fn workspace_command(
    command: WorkspaceCommand,
    config: &mut Config,
    path: Option<&Path>,
    yes: bool,
) -> Result<()> {
    match command {
        WorkspaceCommand::List => {
            for workspace in &config.workspaces {
                println!("{}\t{}", workspace.name, workspace.path.display());
            }
        }
        WorkspaceCommand::Add { path: root, name } => {
            let root = expand_home(&root)?;
            let canonical = root
                .canonicalize()
                .with_context(|| format!("workspace root is unavailable: {}", root.display()))?;
            if home_dir().as_deref() == Some(canonical.as_path()) {
                confirm(
                    "Warning: registering the entire home directory may be expensive.",
                    yes,
                )?;
            }
            let name = name.unwrap_or_else(|| {
                canonical.file_name().map_or_else(
                    || "workspace".into(),
                    |value| value.to_string_lossy().into(),
                )
            });
            config.workspaces.push(WorkspaceConfig {
                name,
                path: canonical,
                max_depth: None,
                include: vec!["**".into()],
                exclude: Vec::new(),
                tags: Vec::new(),
                archived: false,
            });
            let saved = save(config, path)?;
            println!("saved {}", saved.display());
        }
        WorkspaceCommand::Remove { name } => {
            let previous = config.workspaces.len();
            config.workspaces.retain(|workspace| workspace.name != name);
            config.projects.retain(|project| project.workspace != name);
            if previous == config.workspaces.len() {
                bail!("workspace not found: {name}");
            }
            save(config, path)?;
        }
    }
    Ok(())
}

fn repository_command(
    command: RepositoryCommand,
    config: &mut Config,
    path: Option<&Path>,
) -> Result<()> {
    match command {
        RepositoryCommand::Add {
            path: repository,
            workspace,
        } => {
            let repository = expand_home(&repository)?
                .canonicalize()
                .context("repository path is unavailable")?;
            git2_check(&repository)?;
            let workspace = workspace
                .or_else(|| config.workspaces.first().map(|item| item.name.clone()))
                .context("register a workspace before adding an explicit repository")?;
            if !config.workspaces.iter().any(|item| item.name == workspace) {
                bail!("workspace not found: {workspace}");
            }
            config.projects.push(ProjectConfig {
                path: repository,
                workspace,
                display_name: None,
                tags: Vec::new(),
                priority: 0,
                lifecycle: None,
            });
            save(config, path)?;
        }
        RepositoryCommand::Remove { repository } => {
            let previous = config.projects.len();
            config.projects.retain(|project| {
                project.path.to_string_lossy() != repository
                    && project.display_name.as_deref() != Some(&repository)
            });
            if previous == config.projects.len() {
                bail!("explicit repository not found: {repository}");
            }
            save(config, path)?;
        }
    }
    Ok(())
}

async fn diagnostics(config: &Config, privacy: bool) -> Result<()> {
    let mut records = runtime::collect(config).await?;
    if privacy {
        apply_privacy(&mut records);
    }
    for record in &records {
        for finding in audit::inspect(record) {
            println!(
                "{}\t{:?}\t{}\t{}",
                finding.code, finding.severity, record.repository.name, finding.message
            );
        }
    }
    Ok(())
}

async fn doctor(config: &Config, configured_path: Option<&Path>) -> Result<()> {
    println!(
        "Configuration: {}",
        configured_path
            .map(Path::to_path_buf)
            .or_else(config_path)
            .map_or_else(|| "unavailable".into(), |path| path.display().to_string())
    );
    println!(
        "Cache: {}",
        cache_path().map_or_else(|| "unavailable".into(), |path| path.display().to_string())
    );
    println!("Scan depth: {}", config.scan.maximum_depth);
    println!("Repository limit: {}", config.scan.maximum_repositories);
    println!("Status workers: {}", config.status.maximum_workers);
    println!("Fetch concurrency: {}", config.sync.fetch_concurrency);
    println!(
        "Command concurrency: {}",
        config.commands.maximum_concurrency
    );
    let output = ProcessCommand::new("git").arg("--version").output();
    match output {
        Ok(output) => println!("Git: {}", String::from_utf8_lossy(&output.stdout).trim()),
        Err(error) => println!("Git: unavailable ({error})"),
    }
    println!("git2: available");
    for workspace in &config.workspaces {
        println!(
            "Workspace {}: {} ({})",
            workspace.name,
            workspace.path.display(),
            if expand_home(&workspace.path)?.is_dir() {
                "accessible"
            } else {
                "unavailable"
            }
        );
    }
    println!(
        "Detected repositories: {}",
        runtime::collect(config).await?.len()
    );
    println!("Filesystem watcher: disabled (timed/manual refresh)");
    println!("Platform: {}", env::consts::OS);
    Ok(())
}

fn config_command(command: ConfigCommand, config: &Config, path: Option<&Path>) -> Result<()> {
    match command {
        ConfigCommand::Path => println!(
            "{}",
            path.map(Path::to_path_buf)
                .or_else(config_path)
                .context("configuration directory unavailable")?
                .display()
        ),
        ConfigCommand::Show => print!("{}", runtime::config_text(config)?),
        ConfigCommand::Validate => {
            validate(config)?;
            println!("configuration is valid");
        }
    }
    Ok(())
}

fn status_text(record: &RepositoryRecord) -> String {
    let status = &record.snapshot.working_tree;
    match status.state {
        WorkingTreeState::Clean => "clean".into(),
        WorkingTreeState::Unavailable => "unavailable".into(),
        WorkingTreeState::Conflicted => format!("conflicted {}", status.conflicted),
        WorkingTreeState::Dirty if status.modified > 0 => format!("modified {}", status.modified),
        WorkingTreeState::Dirty if status.staged > 0 => format!("staged {}", status.staged),
        WorkingTreeState::Dirty => format!("untracked {}", status.untracked),
    }
}

fn sync_text(record: &RepositoryRecord) -> String {
    match record.snapshot.upstream {
        UpstreamState::Synced => "synced".into(),
        UpstreamState::Ahead { commits } => format!("ahead {commits}"),
        UpstreamState::Behind { commits } => format!("behind {commits}"),
        UpstreamState::Diverged { ahead, behind } => format!("diverged {ahead}/{behind}"),
        UpstreamState::NoUpstream => match record.snapshot.commits.unpushed {
            UnpushedState::Possible { .. } => "possibly unpushed".into(),
            _ => "no upstream".into(),
        },
        UpstreamState::UpstreamMissing => "upstream missing".into(),
        UpstreamState::Unknown => "unknown".into(),
    }
}

fn truncate(value: &str, maximum: usize) -> String {
    if value.chars().count() <= maximum {
        value.into()
    } else {
        value
            .chars()
            .take(maximum.saturating_sub(1))
            .chain(['…'])
            .collect()
    }
}

fn apply_privacy(records: &mut [RepositoryRecord]) {
    let home = home_dir();
    for record in records {
        if let Some(home) = &home
            && let Ok(relative) = record.repository.path.strip_prefix(home)
        {
            record.repository.path = PathBuf::from("~").join(relative);
        }
        if let Some(url) = &mut record.snapshot.remote.primary_url {
            *url = mask_remote(url);
        }
        if let Some(head) = &mut record.snapshot.commits.head {
            head.author = mask_email(&head.author);
        }
        record.snapshot.commits.unpushed = match &record.snapshot.commits.unpushed {
            UnpushedState::Confirmed { count, commits } => UnpushedState::Confirmed {
                count: *count,
                commits: commits
                    .iter()
                    .cloned()
                    .map(|mut commit| {
                        commit.author = mask_email(&commit.author);
                        commit
                    })
                    .collect(),
            },
            other => other.clone(),
        };
    }
}

fn mask_remote(value: &str) -> String {
    if let Some(scheme) = value.find("://") {
        let authority_start = scheme + 3;
        if let Some(path_start_relative) = value[authority_start..].find('/') {
            let path_start = authority_start + path_start_relative;
            if let Some(owner_end_relative) = value[path_start + 1..].find('/') {
                let owner_start = path_start + 1;
                let owner_end = owner_start + owner_end_relative;
                return format!(
                    "{}{}{}",
                    &value[..owner_start],
                    mask_word(&value[owner_start..owner_end]),
                    &value[owner_end..]
                );
            }
        }
    }
    if let Some(colon) = value.find(':')
        && value[..colon].contains('@')
        && let Some(slash) = value[colon + 1..].find('/')
    {
        let owner_start = colon + 1;
        let owner_end = colon + 1 + slash;
        return format!(
            "{}{}{}",
            &value[..owner_start],
            mask_word(&value[owner_start..owner_end]),
            &value[owner_end..]
        );
    }
    value.into()
}

fn mask_email(value: &str) -> String {
    value.find('@').map_or_else(
        || value.into(),
        |at| format!("{}{}", mask_word(&value[..at]), &value[at..]),
    )
}

fn mask_word(value: &str) -> String {
    let mut chars = value.chars();
    chars.next().map_or_else(String::new, |first| {
        format!(
            "{first}{}",
            "•".repeat(value.chars().count().saturating_sub(1))
        )
    })
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn git2_check(path: &Path) -> Result<()> {
    git2::Repository::open(path)
        .with_context(|| format!("not a Git repository: {}", path.display()))?;
    Ok(())
}

#[allow(dead_code)]
fn format_age(time: SystemTime) -> String {
    let seconds = age(SystemTime::now(), time).as_secs();
    if seconds < 3_600 {
        format!("{}m", seconds / 60)
    } else if seconds < 86_400 {
        format!("{}h", seconds / 3_600)
    } else {
        format!("{}d", seconds / 86_400)
    }
}

#[cfg(test)]
mod tests {
    use super::{mask_email, mask_remote, truncate};

    #[test]
    fn privacy_masks_remote_owners_and_email_local_parts() {
        assert_eq!(
            mask_remote("https://example.com/alanersia/repxspace.git"),
            "https://example.com/a••••••••/repxspace.git"
        );
        assert_eq!(
            mask_remote("git@example.com:alanersia/repxspace.git"),
            "git@example.com:a••••••••/repxspace.git"
        );
        assert_eq!(
            mask_email("developer@company.internal"),
            "d••••••••@company.internal"
        );
        assert_eq!(truncate("malicious\u{1b}", 5), "mali…");
    }
}
