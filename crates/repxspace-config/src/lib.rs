use directories::ProjectDirs;
use globset::Glob;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};
use thiserror::Error;

pub const CONFIG_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("configuration directory is unavailable")]
    DirectoryUnavailable,
    #[error("failed to read configuration: {0}")]
    Read(#[from] std::io::Error),
    #[error("invalid TOML: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("invalid configuration: {0}")]
    Invalid(String),
    #[error("failed to encode configuration: {0}")]
    Encode(#[from] toml::ser::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub scan: ScanConfig,
    pub status: StatusConfig,
    pub sync: SyncConfig,
    pub branches: BranchConfig,
    pub commands: CommandPolicy,
    pub editor: Option<ProgramConfig>,
    pub terminal: Option<ProgramConfig>,
    pub workspaces: Vec<WorkspaceConfig>,
    pub projects: Vec<ProjectConfig>,
    pub command: Vec<ProjectCommand>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            scan: ScanConfig::default(),
            status: StatusConfig::default(),
            sync: SyncConfig::default(),
            branches: BranchConfig::default(),
            commands: CommandPolicy::default(),
            editor: Some(ProgramConfig {
                command: vec!["code".into(), "{path}".into()],
            }),
            terminal: None,
            workspaces: Vec::new(),
            projects: Vec::new(),
            command: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScanConfig {
    pub maximum_depth: usize,
    pub follow_symlinks: bool,
    pub maximum_repositories: usize,
    pub maximum_directories: usize,
    pub scan_hidden_directories: bool,
    pub include_nested_repositories: bool,
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            maximum_depth: 5,
            follow_symlinks: false,
            maximum_repositories: 2_000,
            maximum_directories: 100_000,
            scan_hidden_directories: false,
            include_nested_repositories: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatusConfig {
    pub include_untracked_files: bool,
    pub maximum_files_per_repository: usize,
    pub show_ignored_files: bool,
    pub refresh_interval_seconds: u64,
    pub maximum_workers: usize,
}

impl Default for StatusConfig {
    fn default() -> Self {
        Self {
            include_untracked_files: true,
            maximum_files_per_repository: 500,
            show_ignored_files: false,
            refresh_interval_seconds: 30,
            maximum_workers: 8,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SyncConfig {
    pub automatic_fetch: bool,
    pub fetch_on_startup: bool,
    pub fetch_concurrency: usize,
    pub fetch_timeout_seconds: u64,
    pub minimum_fetch_interval_minutes: u64,
    pub prune_on_fetch: bool,
}

impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            automatic_fetch: false,
            fetch_on_startup: false,
            fetch_concurrency: 4,
            fetch_timeout_seconds: 30,
            minimum_fetch_interval_minutes: 30,
            prune_on_fetch: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BranchConfig {
    pub stale_after_days: u64,
    pub protected_names: Vec<String>,
    pub include_remote_branches: bool,
}

impl Default for BranchConfig {
    fn default() -> Self {
        Self {
            stale_after_days: 30,
            protected_names: vec![
                "main".into(),
                "master".into(),
                "develop".into(),
                "dev".into(),
                "production".into(),
                "staging".into(),
                "release/*".into(),
            ],
            include_remote_branches: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CommandPolicy {
    pub allow_execution: bool,
    pub require_confirmation: bool,
    pub maximum_concurrency: usize,
    pub timeout_seconds: u64,
}

impl Default for CommandPolicy {
    fn default() -> Self {
        Self {
            allow_execution: true,
            require_confirmation: true,
            maximum_concurrency: 2,
            timeout_seconds: 900,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramConfig {
    pub command: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceConfig {
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default = "default_include")]
    pub include: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub archived: bool,
}

fn default_include() -> Vec<String> {
    vec!["**".into()]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectConfig {
    pub path: PathBuf,
    pub workspace: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub lifecycle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectCommand {
    pub name: String,
    #[serde(default)]
    pub display_name: Option<String>,
    pub command: Vec<String>,
    #[serde(default)]
    pub detect: Vec<PathBuf>,
}

#[must_use]
pub fn config_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "repxspace").map(|dirs| dirs.config_dir().join("config.toml"))
}

#[must_use]
pub fn cache_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "repxspace").map(|dirs| dirs.cache_dir().join("cache.json"))
}

pub fn load(path: Option<&Path>) -> Result<Config, ConfigError> {
    let path = path
        .map(Path::to_path_buf)
        .or_else(config_path)
        .ok_or(ConfigError::DirectoryUnavailable)?;
    if !path.exists() {
        return Ok(Config::default());
    }
    let config: Config = toml::from_str(&fs::read_to_string(path)?)?;
    validate(&config)?;
    Ok(config)
}

pub fn save(config: &Config, path: Option<&Path>) -> Result<PathBuf, ConfigError> {
    validate(config)?;
    let path = path
        .map(Path::to_path_buf)
        .or_else(config_path)
        .ok_or(ConfigError::DirectoryUnavailable)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, toml::to_string_pretty(config)?)?;
    Ok(path)
}

pub fn validate(config: &Config) -> Result<(), ConfigError> {
    if config.version != CONFIG_VERSION {
        return Err(ConfigError::Invalid(format!(
            "unsupported version {}; expected {CONFIG_VERSION}",
            config.version
        )));
    }
    if config.scan.maximum_depth == 0 || config.scan.maximum_depth > 32 {
        return Err(ConfigError::Invalid(
            "scan maximum_depth must be between 1 and 32".into(),
        ));
    }
    if !(1..=2_000).contains(&config.scan.maximum_repositories) {
        return Err(ConfigError::Invalid(
            "maximum_repositories must be between 1 and 2000".into(),
        ));
    }
    if !(1..=100_000).contains(&config.scan.maximum_directories) {
        return Err(ConfigError::Invalid(
            "maximum_directories must be between 1 and 100000".into(),
        ));
    }
    if config.status.maximum_files_per_repository > 500 {
        return Err(ConfigError::Invalid(
            "maximum_files_per_repository cannot exceed 500".into(),
        ));
    }
    if !(1..=32).contains(&config.status.maximum_workers)
        || !(1..=16).contains(&config.sync.fetch_concurrency)
        || !(1..=16).contains(&config.commands.maximum_concurrency)
    {
        return Err(ConfigError::Invalid("worker limit is out of range".into()));
    }
    if !(1..=300).contains(&config.sync.fetch_timeout_seconds)
        || !(1..=86_400).contains(&config.commands.timeout_seconds)
    {
        return Err(ConfigError::Invalid("timeout is out of range".into()));
    }

    let mut names = HashSet::new();
    let mut roots = Vec::new();
    for workspace in &config.workspaces {
        if !names.insert(workspace.name.as_str()) {
            return Err(ConfigError::Invalid(format!(
                "duplicate workspace name: {}",
                workspace.name
            )));
        }
        let expanded = expand_home(&workspace.path)?;
        reject_unsafe_root(&expanded)?;
        let expanded = expanded.canonicalize().map_err(|_| {
            ConfigError::Invalid(format!(
                "workspace root does not exist: {}",
                expanded.display()
            ))
        })?;
        if !expanded.is_dir() {
            return Err(ConfigError::Invalid(format!(
                "workspace root is not a directory: {}",
                expanded.display()
            )));
        }
        for pattern in workspace.include.iter().chain(&workspace.exclude) {
            Glob::new(pattern).map_err(|error| {
                ConfigError::Invalid(format!("invalid glob {pattern:?}: {error}"))
            })?;
        }
        if let Some(other) = roots
            .iter()
            .find(|other: &&PathBuf| expanded.starts_with(other) || other.starts_with(&expanded))
        {
            return Err(ConfigError::Invalid(format!(
                "overlapping workspace roots: {} and {}",
                other.display(),
                expanded.display()
            )));
        }
        roots.push(expanded);
    }

    let mut projects = HashSet::new();
    for project in &config.projects {
        let path = expand_home(&project.path)?;
        if !projects.insert(path.clone()) {
            return Err(ConfigError::Invalid(format!(
                "duplicate project override: {}",
                path.display()
            )));
        }
        if !names.contains(project.workspace.as_str()) {
            return Err(ConfigError::Invalid(format!(
                "unknown project workspace: {}",
                project.workspace
            )));
        }
    }
    validate_program(config.editor.as_ref())?;
    validate_program(config.terminal.as_ref())?;
    let mut command_names = HashSet::new();
    for command in &config.command {
        if command.command.is_empty() || command.command[0].trim().is_empty() {
            return Err(ConfigError::Invalid(format!(
                "command {} has no executable",
                command.name
            )));
        }
        if !command_names.insert(command.name.as_str()) {
            return Err(ConfigError::Invalid(format!(
                "duplicate command: {}",
                command.name
            )));
        }
    }
    Ok(())
}

fn validate_program(program: Option<&ProgramConfig>) -> Result<(), ConfigError> {
    let Some(program) = program else {
        return Ok(());
    };
    if program.command.is_empty() {
        return Err(ConfigError::Invalid(
            "program command cannot be empty".into(),
        ));
    }
    for argument in &program.command {
        let mut remaining = argument.as_str();
        while let Some(open) = remaining.find('{') {
            let close = remaining[open..]
                .find('}')
                .ok_or_else(|| ConfigError::Invalid("unclosed program placeholder".into()))?
                + open;
            let placeholder = &remaining[open..=close];
            if !matches!(placeholder, "{path}" | "{name}" | "{workspace}") {
                return Err(ConfigError::Invalid(format!(
                    "invalid program placeholder: {placeholder}"
                )));
            }
            remaining = &remaining[close + 1..];
        }
    }
    Ok(())
}

pub fn expand_home(path: &Path) -> Result<PathBuf, ConfigError> {
    let value = path.to_string_lossy();
    if value == "~" || value.starts_with("~/") || value.starts_with("~\\") {
        let home = env::var_os("HOME")
            .or_else(|| env::var_os("USERPROFILE"))
            .ok_or_else(|| ConfigError::Invalid("home directory is unavailable".into()))?;
        let suffix = value
            .strip_prefix("~/")
            .or_else(|| value.strip_prefix("~\\"))
            .unwrap_or("");
        return Ok(PathBuf::from(home).join(suffix));
    }
    Ok(path.to_path_buf())
}

pub fn reject_unsafe_root(path: &Path) -> Result<(), ConfigError> {
    if path.parent().is_none() {
        return Err(ConfigError::Invalid(
            "filesystem root cannot be a workspace".into(),
        ));
    }
    #[cfg(unix)]
    if ["/proc", "/sys", "/dev", "/run"]
        .iter()
        .any(|blocked| path == Path::new(blocked) || path.starts_with(blocked))
    {
        return Err(ConfigError::Invalid(format!(
            "unsafe workspace root: {}",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Config, ProgramConfig, WorkspaceConfig, validate};
    use tempfile::tempdir;

    #[test]
    fn rejects_root_and_duplicate_names() {
        let mut config = Config::default();
        config.workspaces.push(WorkspaceConfig {
            name: "all".into(),
            path: "/".into(),
            max_depth: None,
            include: vec!["**".into()],
            exclude: Vec::new(),
            tags: Vec::new(),
            archived: false,
        });
        assert!(validate(&config).is_err());
    }

    #[test]
    fn rejects_overlap_and_unknown_placeholder() {
        let root = tempdir().unwrap();
        let nested = root.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        let mut config = Config {
            workspaces: vec![
                WorkspaceConfig {
                    name: "root".into(),
                    path: root.path().into(),
                    max_depth: None,
                    include: vec!["**".into()],
                    exclude: Vec::new(),
                    tags: Vec::new(),
                    archived: false,
                },
                WorkspaceConfig {
                    name: "nested".into(),
                    path: nested,
                    max_depth: None,
                    include: vec!["**".into()],
                    exclude: Vec::new(),
                    tags: Vec::new(),
                    archived: false,
                },
            ],
            ..Config::default()
        };
        assert!(validate(&config).is_err());

        config.workspaces.truncate(1);
        config.editor = Some(ProgramConfig {
            command: vec!["code".into(), "{unsafe}".into()],
        });
        assert!(validate(&config).is_err());
    }
}
