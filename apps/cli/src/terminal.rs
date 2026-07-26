use anyhow::{Context, Result, bail};
use std::io::{self, IsTerminal, Write};

pub fn confirm(prompt: &str, yes: bool) -> Result<()> {
    println!("{prompt}");
    if yes {
        return Ok(());
    }
    if !io::stdin().is_terminal() {
        bail!("confirmation required; rerun interactively or pass --yes");
    }
    print!("Continue? [y/N] ");
    io::stdout().flush().context("failed to write prompt")?;
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .context("failed to read confirmation")?;
    if answer.trim().eq_ignore_ascii_case("y") || answer.trim().eq_ignore_ascii_case("yes") {
        Ok(())
    } else {
        bail!("cancelled")
    }
}
