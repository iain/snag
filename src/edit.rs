use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::output::say;
use crate::process::non_empty_var;
use crate::store::Store;

/// Lets the user edit a copy, as other sessions can change the snag while the
/// editor is open. It doesn't need to be readable for snag, so a mistake in
/// its file can be fixed.
pub fn edit(store: &Store, id: u32) -> Result<()> {
    let before = store.list.text_of(id)?;
    let dir = tempfile::Builder::new()
        .prefix("snag-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir()?;
    let copy = dir.path().join(format!("{id}.md"));
    fs::write(&copy, &before)?;

    let result = open_in_editor(&copy).and_then(|()| put_back(store, id, &before, &copy));
    if result.is_err() && has_work(dir.path(), &copy, &before) {
        let _ = dir.keep();
        result.with_context(|| format!("your edit is kept in {}", copy.display()))
    } else {
        result?;
        // Says so when there's a mistake in it.
        store.list.entry(id)?;
        Ok(())
    }
}

/// An editor that crashed can leave another file, to recover the edit from.
fn has_work(dir: &Path, copy: &Path, before: &[u8]) -> bool {
    let has_other_files = fs::read_dir(dir).is_ok_and(|files| files.count() > 1);
    let is_changed = fs::read(copy).is_ok_and(|text| text != before);
    has_other_files || is_changed
}

fn open_in_editor(file: &Path) -> Result<()> {
    let editor = non_empty_var("VISUAL")
        .or_else(|| non_empty_var("EDITOR"))
        .context("set EDITOR to the editor you want to use")?;
    // So it can be found when snag is stopped before the editor is.
    eprintln!("snag: waiting until your editor closes {}", file.display());
    // It can have options, such as "code --wait", so a shell has to run it.
    let status = Command::new("sh")
        .args(["-c", &format!("{editor} \"$1\""), "sh"])
        .arg(file)
        .status()
        .context("could not run sh")?;
    if status.success() {
        Ok(())
    } else {
        bail!("the editor \"{editor}\" failed, so nothing changed")
    }
}

fn put_back(store: &Store, id: u32, before: &[u8], copy: &Path) -> Result<()> {
    let after = fs::read(copy)?;
    if after == before {
        say("Nothing changed. If the editor is still open, it has to wait, like code --wait");
    } else {
        replace(store, id, before, &after)?;
    }
    Ok(())
}

fn replace(store: &Store, id: u32, before: &[u8], after: &[u8]) -> Result<()> {
    let change = store.change()?;
    if store.list.text_of(id)? != before {
        bail!("snag {id} was changed while you were editing it");
    }
    // Also with a mistake in it. Then the next change saves it in the history.
    change.write_text(id, after)?;
    if let Ok(entry) = change.entry(id) {
        change.commit("edit", [&entry]);
    }
    Ok(())
}
