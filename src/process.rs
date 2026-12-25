use std::env;
use std::io::ErrorKind;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Runs a command and returns what it printed. When it fails, the error is
/// what it printed to stderr.
pub fn run(command: &mut Command) -> Result<String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = match command.output() {
        Err(error) if error.kind() == ErrorKind::NotFound => bail!("{program} isn't installed"),
        result => result.with_context(|| format!("could not run {program}"))?,
    };
    if output.status.success() {
        Ok(String::from_utf8(output.stdout)?.trim_end().to_string())
    } else {
        let error = String::from_utf8_lossy(&output.stderr);
        bail!("{program} failed: {}", error.trim_end())
    }
}

pub fn non_empty_var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}
