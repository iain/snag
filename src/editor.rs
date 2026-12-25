use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::process::non_empty_var;

/// Opens a file in the user's editor, and waits until it's closed.
pub fn edit(path: &Path) -> Result<()> {
    let editor = non_empty_var("VISUAL")
        .or_else(|| non_empty_var("EDITOR"))
        .context("set EDITOR to the editor you want to use")?;
    // It can have options, such as "code --wait", so a shell has to run it.
    let status = Command::new("sh")
        .args(["-c", &format!("{editor} \"$1\""), "sh"])
        .arg(path)
        .status()
        .context("could not run sh")?;
    if !status.success() {
        bail!("the editor \"{editor}\" failed");
    }
    Ok(())
}
