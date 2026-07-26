use repxspace_core::sanitize_terminal;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use thiserror::Error;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    time,
};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Error)]
pub enum CommandError {
    #[error("command definition is empty")]
    UnsafeDefinition,
    #[error("working directory is unavailable: {0}")]
    InvalidWorkingDirectory(PathBuf),
    #[error("command is unavailable: {0}")]
    NotAvailable(String),
    #[error("command timed out")]
    Timeout,
    #[error("command was cancelled")]
    Cancelled,
    #[error("command failed: {0}")]
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub timeout: Duration,
    pub output_limit: usize,
}

#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

pub async fn run(
    spec: &CommandSpec,
    cancellation: &CancellationToken,
) -> Result<CommandOutput, CommandError> {
    let executable = spec
        .argv
        .first()
        .filter(|value| !value.trim().is_empty())
        .ok_or(CommandError::UnsafeDefinition)?;
    let cwd = spec
        .cwd
        .canonicalize()
        .map_err(|_| CommandError::InvalidWorkingDirectory(spec.cwd.clone()))?;
    if !cwd.is_dir() {
        return Err(CommandError::InvalidWorkingDirectory(cwd));
    }
    let mut command = Command::new(executable);
    command
        .args(&spec.argv[1..])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|error| CommandError::NotAvailable(sanitize_terminal(&error.to_string())))?;
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdout_task = tokio::spawn(read_bounded(stdout, spec.output_limit));
    let stderr_task = tokio::spawn(read_bounded(stderr, spec.output_limit));

    let status = tokio::select! {
        status = child.wait() => status.map_err(|error| CommandError::Failed(sanitize_terminal(&error.to_string())))?,
        () = cancellation.cancelled() => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            return Err(CommandError::Cancelled);
        }
        () = time::sleep(spec.timeout) => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            return Err(CommandError::Timeout);
        }
    };
    let (stdout, stdout_truncated) = stdout_task
        .await
        .map_err(|error| CommandError::Failed(error.to_string()))?;
    let (stderr, stderr_truncated) = stderr_task
        .await
        .map_err(|error| CommandError::Failed(error.to_string()))?;
    Ok(CommandOutput {
        exit_code: status.code(),
        stdout: sanitize_terminal(&String::from_utf8_lossy(&stdout)),
        stderr: sanitize_terminal(&String::from_utf8_lossy(&stderr)),
        truncated: stdout_truncated || stderr_truncated,
    })
}

async fn read_bounded(mut reader: impl AsyncRead + Unpin, limit: usize) -> (Vec<u8>, bool) {
    let mut retained = Vec::with_capacity(limit.min(64 * 1024));
    let mut buffer = [0_u8; 8192];
    let mut truncated = false;
    while let Ok(read) = reader.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(retained.len());
        retained.extend_from_slice(&buffer[..read.min(remaining)]);
        truncated |= read > remaining;
    }
    (retained, truncated)
}

#[must_use]
pub fn detected(spec: &CommandSpec, markers: &[PathBuf]) -> bool {
    markers.is_empty() || markers.iter().any(|marker| spec.cwd.join(marker).is_file())
}

pub fn substitute(
    argv: &[String],
    path: &Path,
    name: &str,
    workspace: &str,
) -> Result<Vec<String>, CommandError> {
    argv.iter()
        .map(|argument| {
            let expanded = argument
                .replace("{path}", &path.to_string_lossy())
                .replace("{name}", name)
                .replace("{workspace}", workspace);
            if expanded.contains('{') || expanded.contains('}') {
                Err(CommandError::UnsafeDefinition)
            } else {
                Ok(expanded)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{CommandSpec, run, substitute};
    use std::{path::Path, time::Duration};
    use tempfile::tempdir;
    use tokio_util::sync::CancellationToken;

    #[test]
    fn substitutes_arguments_without_a_shell() {
        let result = substitute(
            &["code".into(), "{path}".into()],
            Path::new("/tmp/a;echo bad"),
            "a",
            "w",
        )
        .unwrap();
        assert_eq!(result, ["code", "/tmp/a;echo bad"]);
    }

    #[tokio::test]
    async fn output_is_bounded() {
        let dir = tempdir().unwrap();
        let output = run(
            &CommandSpec {
                argv: vec!["git".into(), "--version".into()],
                cwd: dir.path().into(),
                timeout: Duration::from_secs(5),
                output_limit: 3,
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(output.stdout.len(), 3);
        assert!(output.truncated);
    }
}
