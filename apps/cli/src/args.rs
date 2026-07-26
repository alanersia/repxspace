use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "repxspace",
    version,
    about = "One workspace for every repository on your machine"
)]
pub struct Cli {
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,
    #[arg(long, global = true)]
    pub privacy: bool,
    #[arg(long, global = true)]
    pub yes: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Scan(ScanArgs),
    Status(StatusArgs),
    Inspect { repository: String },
    Refresh { repository: String },
    Fetch(FetchArgs),
    Pull { repository: String },
    Branches { repository: String },
    Run(RunArgs),
    Open { repository: String },
    Terminal { repository: String },
    Workspace(WorkspaceArgs),
    Repository(RepositoryArgs),
    Diagnostics,
    Doctor,
    Config(ConfigArgs),
    Completions { shell: clap_complete::Shell },
}

#[derive(Debug, Args)]
pub struct ScanArgs {
    pub path: Option<PathBuf>,
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
pub struct StatusArgs {
    #[arg(long)]
    pub workspace: Option<String>,
    #[arg(long)]
    pub dirty: bool,
    #[arg(long)]
    pub unpushed: bool,
    #[arg(long, value_enum, default_value_t = OutputFormat::Terminal)]
    pub format: OutputFormat,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum OutputFormat {
    Terminal,
    Json,
    Csv,
}

#[derive(Debug, Args)]
pub struct FetchArgs {
    pub repository: Option<String>,
    #[arg(long)]
    pub workspace: Option<String>,
    #[arg(long)]
    pub dirty_only: bool,
    #[arg(long)]
    pub all: bool,
    #[arg(long)]
    pub prune: bool,
}

#[derive(Debug, Args)]
pub struct RunArgs {
    pub command: String,
    pub repository: Option<String>,
    #[arg(long)]
    pub workspace: Option<String>,
    #[arg(long)]
    pub jobs: Option<usize>,
}

#[derive(Debug, Args)]
pub struct WorkspaceArgs {
    #[command(subcommand)]
    pub command: WorkspaceCommand,
}

#[derive(Debug, Subcommand)]
pub enum WorkspaceCommand {
    List,
    Add {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
    },
    Remove {
        name: String,
    },
}

#[derive(Debug, Args)]
pub struct RepositoryArgs {
    #[command(subcommand)]
    pub command: RepositoryCommand,
}

#[derive(Debug, Subcommand)]
pub enum RepositoryCommand {
    Add {
        path: PathBuf,
        #[arg(long)]
        workspace: Option<String>,
    },
    Remove {
        repository: String,
    },
}

#[derive(Debug, Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub command: ConfigCommand,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    Path,
    Show,
    Validate,
}
