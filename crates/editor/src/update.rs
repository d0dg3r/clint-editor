//! Looks for a newer version in the public list of releases, at most once a day. The request
//! says nothing about the person, the project or this version. Whatever goes wrong with it
//! stays silent, because it is nothing the user has to deal with.

use crate::whisper::{command, curl};
use crate::{log, project_file};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const RELEASES: &str = "https://api.github.com/repos/d0dg3r/clint-editor/releases?per_page=30";
const PAGES: &str = "https://github.com/d0dg3r/clint-editor/releases/tag";
const NOTE: &str = "updates.json";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// The tag that always names the latest nightly build. Its version is in the title.
const NIGHTLY: &str = "nightly";
/// A longer answer or version is not one of ours.
const LONGEST_ANSWER: u64 = 8 * 1024 * 1024;
const LONGEST_VERSION: usize = 40;

/// A version of Clint that can be downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release(Version);

impl Release {
    pub fn version(&self) -> String {
        self.0.to_string()
    }

    /// The page to download it from.
    pub fn page(&self) -> String {
        if is_nightly(&self.0) {
            format!("{PAGES}/{NIGHTLY}")
        } else {
            format!("{PAGES}/v{}", self.0)
        }
    }
}

/// What is kept in the data folder.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Note {
    wanted: bool,
    /// When the list was asked for last, in seconds since 1970.
    asked: u64,
    /// The newest version the list named then.
    found: Option<String>,
    dismissed: Option<String>,
}

impl Default for Note {
    fn default() -> Self {
        Self {
            wanted: true,
            asked: 0,
            found: None,
            dismissed: None,
        }
    }
}

/// Looks for versions newer than the running one, and remembers what the user wants to hear.
#[derive(Clone)]
pub struct Updates {
    note: PathBuf,
    running: String,
    source: String,
}

impl Updates {
    /// `running` is the version of this program, such as `1.0.0-rc.1`.
    pub fn new(data_folder: &Path, running: &str) -> Self {
        Self {
            note: data_folder.join(NOTE),
            running: running.to_owned(),
            source: RELEASES.to_owned(),
        }
    }

    /// Asks this address instead of the official one. For tests.
    pub fn with_source(mut self, address: &str) -> Self {
        self.source = address.to_owned();
        self
    }

    /// Whether to look at all. It is on until the user switches it off.
    pub fn wanted(&self) -> bool {
        self.read().wanted
    }

    pub fn set_wanted(&self, wanted: bool) {
        self.change(|note| note.wanted = wanted);
    }

    /// The newest version the user should hear about. Asks the network if that was not done
    /// within a day before `now`, so this can take a while.
    pub fn look(&self, now: SystemTime) -> Option<Release> {
        let running = parse(&self.running)?;
        let note = self.read();
        if !note.wanted {
            return None;
        }
        let now = now.duration_since(UNIX_EPOCH).ok()?.as_secs();
        // A time that lies ahead comes from a clock that was wrong.
        let recent = note.asked <= now && now - note.asked < DAY.as_secs();
        if !recent {
            // Noted first: without the note it would ask at every start.
            if !self.change(|note| note.asked = now) {
                return None;
            }
            if let Some(answer) = self.ask() {
                let found = newest(&answer, &running).map(|version| version.to_string());
                self.change(|note| note.found = found);
            }
        }
        // Read again: the user may have switched it off in the meantime.
        let note = self.read();
        if !note.wanted || note.found == note.dismissed {
            return None;
        }
        let found = parse(&note.found?)?;
        // It may have been installed since.
        is_newer(&found, &running).then_some(Release(found))
    }

    /// Never tells about this version again.
    pub fn dismiss(&self, release: &Release) {
        self.change(|note| note.dismissed = Some(release.version()));
    }

    fn read(&self) -> Note {
        match std::fs::read(&self.note) {
            // Whoever switched it off must not be asked for because the note is damaged.
            Ok(note) => serde_json::from_slice(&note).unwrap_or(Note {
                wanted: false,
                ..Note::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Note::default(),
            Err(_) => Note {
                wanted: false,
                ..Note::default()
            },
        }
    }

    /// Changes the note, unless it cannot be written.
    fn change(&self, change: impl FnOnce(&mut Note)) -> bool {
        // Looking runs beside the window, which changes the note as well.
        static CHANGING: Mutex<()> = Mutex::new(());
        let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut note = self.read();
        change(&mut note);
        let written = serde_json::to_vec_pretty(&note)
            .map_err(Into::into)
            .and_then(|contents| {
                std::fs::create_dir_all(self.note.parent().unwrap_or(Path::new("")))?;
                project_file::replace(&self.note, &contents)
            });
        if let Err(error) = &written {
            log::fault_with("cannot write", &self.note, error);
        }
        written.is_ok()
    }

    fn ask(&self) -> Option<Vec<u8>> {
        let mut curl = command(curl())
            // Must come first: the user's own settings could add something about them.
            .arg("--disable")
            .args(["--silent", "--fail", "--location", "--max-redirs", "3"])
            .args(["--proto-redir", "=https", "--max-time", "20"])
            // GitHub wants a name. Not the version, and not that of curl.
            .args(["--user-agent", "Clint"])
            .args(["--header", "Accept: application/vnd.github+json"])
            .arg(&self.source)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut answer = Vec::new();
        let read = curl
            .stdout
            .take()?
            .take(LONGEST_ANSWER)
            .read_to_end(&mut answer);
        // The pipe is closed now, so that curl ends even if it has more to say.
        let ended = curl.wait().ok()?;
        (read.is_ok() && ended.success()).then_some(answer)
    }
}

/// One entry of the list of releases.
#[derive(Deserialize)]
struct Entry {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    draft: bool,
    prerelease: bool,
}

/// The newest version in the list that whoever runs `running` should hear about.
fn newest(answer: &[u8], running: &Version) -> Option<Version> {
    let entries: Vec<serde_json::Value> = serde_json::from_slice(answer).ok()?;
    entries
        .into_iter()
        // An entry that cannot be read does not hide the others.
        .filter_map(|entry| serde_json::from_value::<Entry>(entry).ok())
        .filter(|entry| !entry.draft && (!entry.prerelease || !running.pre.is_empty()))
        .filter_map(|entry| {
            if entry.tag_name == NIGHTLY {
                parse(entry.name?.split(' ').next_back()?).filter(is_nightly)
            } else {
                parse(entry.tag_name.strip_prefix('v')?).filter(|version| !is_nightly(version))
            }
        })
        .filter(|version| is_newer(version, running))
        .max()
}

fn parse(version: &str) -> Option<Version> {
    if version.len() > LONGEST_VERSION {
        return None;
    }
    Version::parse(version)
        .ok()
        .filter(|version| version.build.is_empty())
}

fn is_nightly(version: &Version) -> bool {
    version.pre.split('.').next() == Some(NIGHTLY)
}

/// Whether whoever runs `running` should hear about `version`: of pre-releases only those
/// who run one, and of nightly builds only those who run one of these.
fn is_newer(version: &Version, running: &Version) -> bool {
    let numbers = |version: &Version| (version.major, version.minor, version.patch);
    match (is_nightly(version), is_nightly(running)) {
        (true, false) => false,
        // Nightly builds go on under the numbers of a release that is already out, so only
        // higher numbers are surely newer.
        (false, true) => numbers(version) > numbers(running),
        _ => version > running && (version.pre.is_empty() || !running.pre.is_empty()),
    }
}
