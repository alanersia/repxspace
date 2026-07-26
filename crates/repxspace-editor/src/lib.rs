use repxspace_command::{CommandError, substitute};
use std::{path::Path, process::Command};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EditorError {
    #[error(transparent)]
    Invalid(#[from] CommandError),
    #[error("editor or terminal command is empty")]
    Empty,
    #[error("failed to start program: {0}")]
    Start(#[from] std::io::Error),
}

pub fn open(argv: &[String], path: &Path, name: &str, workspace: &str) -> Result<u32, EditorError> {
    let argv = substitute(argv, path, name, workspace)?;
    let executable = argv.first().ok_or(EditorError::Empty)?;
    let child = Command::new(executable)
        .args(&argv[1..])
        .current_dir(path)
        .spawn()?;
    Ok(child.id())
}
