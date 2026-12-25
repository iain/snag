use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::entry::Entry;
use crate::git::{History, git_dir, repo_exists, repo_name, shared_by_worktrees};
use crate::process::non_empty_var;

const NEXT_ID: &str = "next-id";
/// Holds the path of the repo's git directory.
const OWNER: &str = "repo";

/// The entries of one repo: a directory with a Markdown file per entry.
pub struct List {
    pub repo: String,
    dir: PathBuf,
}

/// The list of the repo we're in, with what it takes to change it.
pub struct Store {
    pub list: List,
    git_dir: PathBuf,
    history: History,
}

/// What could be read of the list.
pub struct Listing {
    pub entries: Vec<Entry>,
    pub unreadable: usize,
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
        let git_dir = git_dir()?;
        let repo = repo_name(&git_dir)?;
        let dir = root.join(&repo);
        let store = Self {
            list: List { repo, dir },
            git_dir,
            history: History { root },
        };
        store.check_owner()?;
        Ok(store)
    }

    /// Another repo with the same name would get its snags checked against the
    /// wrong pull requests. A repo that was moved keeps its list.
    fn check_owner(&self) -> Result<()> {
        let file = self.list.dir.join(OWNER);
        if file.exists() {
            let owner = fs::read_to_string(file)?;
            let owner = shared_by_worktrees(Path::new(owner.trim_end()));
            if owner != self.git_dir && repo_exists(&owner) {
                bail!(
                    "the list \"{}\" belongs to {}: set SNAG_DIR to keep another one for this repo",
                    self.list.repo,
                    owner.display()
                );
            }
        }
        Ok(())
    }

    pub fn change(&self) -> Result<Change<'_>> {
        fs::create_dir_all(&self.list.dir)?;
        let lock = File::create(self.history.root.join(".lock"))?;
        lock.lock()?;
        self.check_owner()?;
        // What a change replaces or removes has to be in the history first.
        self.save("edit by hand")?;
        Ok(Change {
            store: self,
            _lock: lock,
        })
    }

    fn save(&self, message: &str) -> Result<()> {
        let repo = &self.list.repo;
        self.history.save(repo, &format!("{repo}: {message}"))
    }
}

impl List {
    /// The lists of all repos, by name.
    pub fn all() -> Result<Vec<Self>> {
        let root = root()?;
        if is_missing(&root) {
            return Ok(Vec::new());
        }
        let mut lists = Vec::new();
        let files =
            fs::read_dir(&root).with_context(|| format!("could not read {}", root.display()))?;
        for file in files {
            let file = file?;
            let repo = file.file_name().to_string_lossy().into_owned();
            // The history and its lock are next to the lists.
            if repo != ".git" && !file.path().is_file() {
                lists.push(Self {
                    repo,
                    dir: file.path(),
                });
            }
        }
        lists.sort_by(|a, b| a.repo.cmp(&b.repo));
        Ok(lists)
    }

    /// Warns about files it can't read, rather than hiding the others.
    pub fn read_all(&self) -> Result<Listing> {
        let mut entries = Vec::new();
        let mut unreadable = 0;
        for id in self.ids()? {
            let path = self.path_of(id);
            match read(id, &path) {
                Ok(entry) => entries.push(entry),
                // Another session just finished it.
                Err(_) if is_missing(&path) => {}
                Err(error) => {
                    eprintln!("snag: {error:#}");
                    unreadable += 1;
                }
            }
        }
        Ok(Listing {
            entries,
            unreadable,
        })
    }

    /// The numbers of the files, lowest first.
    fn ids(&self) -> Result<Vec<u32>> {
        if is_missing(&self.dir) {
            return Ok(Vec::new());
        }
        let mut ids = Vec::new();
        let files = fs::read_dir(&self.dir)
            .with_context(|| format!("could not read {}", self.dir.display()))?;
        for file in files {
            if let Some(id) = id_of(&file?.path()) {
                ids.push(id);
            }
        }
        ids.sort();
        Ok(ids)
    }

    pub fn entry(&self, id: u32) -> Result<Entry> {
        read(id, &self.existing_path_of(id)?)
    }

    /// Everything in its file, also when there's a mistake in it.
    pub fn text_of(&self, id: u32) -> Result<Vec<u8>> {
        let path = self.existing_path_of(id)?;
        fs::read(&path).with_context(|| format!("could not read {}", path.display()))
    }

    fn existing_path_of(&self, id: u32) -> Result<PathBuf> {
        let path = self.path_of(id);
        if is_missing(&path) {
            bail!("there is no snag {id}");
        }
        Ok(path)
    }

    pub fn path_of(&self, id: u32) -> PathBuf {
        self.dir.join(format!("{id}.md"))
    }
}

impl Change<'_> {
    pub fn entry(&self, id: u32) -> Result<Entry> {
        self.store.list.entry(id)
    }

    /// Fails when one of them doesn't exist, so a command does all or nothing.
    pub fn entries_with(&self, ids: &[u32]) -> Result<Vec<Entry>> {
        let ids = BTreeSet::from_iter(ids);
        ids.into_iter().map(|id| self.entry(*id)).collect()
    }

    /// Counted in a file, as a number must keep meaning the same snag after
    /// it's done.
    pub fn new_id(&self) -> Result<u32> {
        let path = self.store.list.dir.join(NEXT_ID);
        let next = if path.exists() {
            fs::read_to_string(&path)?
                .trim()
                .parse()
                .with_context(|| format!("{} doesn't hold a number", path.display()))?
        } else {
            1
        };
        // The counter can be behind when files were added by hand.
        let highest = self.store.list.ids()?.last().copied().unwrap_or(0);
        let id = next.max(highest + 1);
        self.replace(&path, format!("{}\n", id + 1).as_bytes())?;
        Ok(id)
    }

    pub fn write(&self, entry: &Entry) -> Result<()> {
        self.write_text(entry.id, entry.render()?.as_bytes())
    }

    pub fn write_text(&self, id: u32, text: &[u8]) -> Result<()> {
        self.claim_list()?;
        self.replace(&self.store.list.path_of(id), text)
    }

    /// Only when there's something to change, so a mistake in the wrong repo
    /// doesn't keep the right one out.
    fn claim_list(&self) -> Result<()> {
        let owner = format!("{}\n", self.store.git_dir.display());
        self.replace(&self.store.list.dir.join(OWNER), owner.as_bytes())
    }

    /// In one step, so nobody reads half a file, or is left with one after a
    /// crash or on a full disk.
    fn replace(&self, path: &Path, text: &[u8]) -> Result<()> {
        let new = self.store.list.dir.join(".new");
        fs::write(&new, text)?;
        fs::rename(new, path)?;
        Ok(())
    }

    pub fn remove(&self, id: u32) -> Result<()> {
        self.claim_list()?;
        fs::remove_file(self.store.list.path_of(id))?;
        Ok(())
    }

    /// Saves the change in the history, and lets the next process have its turn.
    /// Only warns when that fails, as the change itself is made. The next one
    /// saves it first.
    pub fn commit<'e>(self, action: &str, entries: impl IntoIterator<Item = &'e Entry>) {
        let names: Vec<String> = entries
            .into_iter()
            .map(|entry| format!("{}, {}", entry.id, entry.title))
            .collect();
        let message = format!("{action} {}", names.join("; "));
        if let Err(error) = self.store.save(&message) {
            eprintln!("snag: {error:#}");
        }
    }
}

/// Not when we can't tell, for example without permission to look.
fn is_missing(path: &Path) -> bool {
    matches!(path.try_exists(), Ok(false))
}

fn read(id: u32, path: &Path) -> Result<Entry> {
    fs::read_to_string(path)
        .map_err(Into::into)
        .and_then(|text| Entry::parse(id, &text))
        .with_context(|| format!("could not read {}, so fix or delete it", path.display()))
}

/// Only for the name a snag's file has, so 1.md but not 001.md.
fn id_of(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let id = name.strip_suffix(".md")?.parse().ok()?;
    if name == format!("{id}.md") {
        Some(id)
    } else {
        None
    }
}

fn root() -> Result<PathBuf> {
    if let Some(dir) = non_empty_var("SNAG_DIR") {
        Ok(PathBuf::from(dir))
    } else if let Some(state) = non_empty_var("XDG_STATE_HOME") {
        Ok(PathBuf::from(state).join("snag"))
    } else {
        let home = env::home_dir().context("could not find the home directory")?;
        Ok(home.join(".local/state/snag"))
    }
}
