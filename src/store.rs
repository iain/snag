use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::entry::Entry;
use crate::git::{History, git};

const NEXT_ID: &str = "next-id";

/// The entries of one repo: a directory with a Markdown file per entry.
pub struct Store {
    root: PathBuf,
    repo: String,
    dir: PathBuf,
}

/// A change to the list. Only one process at a time can have one, so what it
/// reads is still true when it writes.
pub struct Change<'a> {
    store: &'a Store,
    _lock: File,
}

impl Store {
    /// The list of the repo we're in, which all its worktrees share.
    pub fn open() -> Result<Self> {
        let root = root()?;
        let repo = repo_name()?;
        let dir = root.join(&repo);
        Ok(Self { root, repo, dir })
    }

    pub fn change(&self) -> Result<Change<'_>> {
        fs::create_dir_all(&self.dir)?;
        let lock = File::create(self.root.join(".lock"))?;
        lock.lock()?;
        History { root: &self.root }.start()?;
        self.save("edit by hand")?;
        Ok(Change {
            store: self,
            _lock: lock,
        })
    }

    fn save(&self, message: &str) -> Result<()> {
        let history = History { root: &self.root };
        history.save(&self.repo, &format!("{}: {message}", self.repo))
    }

    /// Warns about files it can't read, rather than hiding the others.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        if !self.dir.exists() {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for file in fs::read_dir(&self.dir)? {
            let path = file?.path();
            if let Some(id) = id_of(&path) {
                match read(id, &path) {
                    Ok(entry) => entries.push(entry),
                    Err(error) => eprintln!("snag: {error:#}"),
                }
            }
        }
        entries.sort_by_key(|entry| entry.id);
        Ok(entries)
    }

    pub fn entry(&self, id: u32) -> Result<Entry> {
        let path = self.path_of(id);
        if !path.exists() {
            bail!("there is no snag {id}");
        }
        read(id, &path)
    }

    /// Fails when one of them doesn't exist, so a command does all or nothing.
    pub fn entries_with(&self, ids: &[u32]) -> Result<Vec<Entry>> {
        let ids = BTreeSet::from_iter(ids);
        ids.into_iter().map(|id| self.entry(*id)).collect()
    }

    pub fn path_of(&self, id: u32) -> PathBuf {
        self.dir.join(format!("{id}.md"))
    }
}

impl Change<'_> {
    pub fn add(&self, mut entry: Entry) -> Result<Entry> {
        entry.id = self.next_id()?;
        fs::write(self.store.dir.join(NEXT_ID), format!("{}\n", entry.id + 1))?;
        self.write(&entry)?;
        Ok(entry)
    }

    pub fn write(&self, entry: &Entry) -> Result<()> {
        // A session listing them at the same time must not read half a file.
        let new = self.store.dir.join(".new");
        fs::write(&new, entry.render()?)?;
        fs::rename(new, self.store.path_of(entry.id))?;
        Ok(())
    }

    pub fn remove(&self, id: u32) -> Result<()> {
        fs::remove_file(self.store.path_of(id))?;
        Ok(())
    }

    /// Saves the change in the history, and lets the next process have its turn.
    pub fn commit(self, message: &str) -> Result<()> {
        self.store.save(message)
    }

    /// Counted in a file, as a number must keep meaning the same snag after
    /// it's done.
    fn next_id(&self) -> Result<u32> {
        let path = self.store.dir.join(NEXT_ID);
        if path.exists() {
            fs::read_to_string(&path)?
                .trim()
                .parse()
                .with_context(|| format!("{} doesn't hold a number", path.display()))
        } else {
            Ok(1)
        }
    }
}

fn read(id: u32, path: &Path) -> Result<Entry> {
    fs::read_to_string(path)
        .map_err(Into::into)
        .and_then(|text| Entry::parse(id, &text))
        .with_context(|| format!("could not read {}", path.display()))
}

fn id_of(path: &Path) -> Option<u32> {
    if path.extension()? == "md" {
        path.file_stem()?.to_str()?.parse().ok()
    } else {
        None
    }
}

fn root() -> Result<PathBuf> {
    if let Some(dir) = set_var("SNAG_DIR") {
        Ok(PathBuf::from(dir))
    } else if let Some(state) = set_var("XDG_STATE_HOME") {
        Ok(PathBuf::from(state).join("snag"))
    } else {
        let home = set_var("HOME").context("HOME isn't set")?;
        Ok(PathBuf::from(home).join(".local/state/snag"))
    }
}

fn set_var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

/// The name of the main checkout's directory, also from another worktree.
fn repo_name() -> Result<String> {
    let git_dir = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .context("not in a git repo")?;
    let name = Path::new(&git_dir)
        .parent()
        .and_then(Path::file_name)
        .context("could not find the repo's directory")?;
    Ok(name.to_string_lossy().into_owned())
}
