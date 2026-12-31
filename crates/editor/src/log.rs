//! The log in the data folder and the report made of it. What is private never gets into
//! the log: paths, file names, the user's name and the words of texts are left out before a
//! line is written, so the report can show the lines as they are. The console still gets
//! everything. Nothing is ever sent.

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::fmt::{Display, Write as _};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

const FILE: &str = "clint.log";
/// The log before the current one. The next one replaces it.
const OLD_FILE: &str = "clint.old.log";
/// A log that has grown beyond this many bytes becomes the old one.
const LARGEST: u64 = 128 * 1024;
/// How many characters of one fault are kept.
const LONGEST: usize = 600;
/// How often the same fault is written in one run: a damaged video can report one per picture.
const REPEATS: u32 = 5;
/// How many different faults are written in one run.
const DIFFERENT: usize = 500;
/// How many of the last lines the report shows.
const REPORTED: usize = 40;

/// Why something failed, in words that are the same on every computer. They are kept
/// even where the text around them may name a file.
const REASONS: [&str; 15] = [
    "No such file or directory",
    "Permission denied",
    "Operation not permitted",
    "No space left on device",
    "Read-only file system",
    "Input/output error",
    "Broken pipe",
    "Invalid argument",
    "Invalid data found when processing input",
    "Cannot allocate memory",
    "Function not implemented",
    "Generic error in an external library",
    "Conversion failed",
    "is missing",
    "is from a newer version",
];

/// What the app runs on and uses, for the report.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Fact {
    GraphicsCard,
    Decoder,
    Encoder,
}

const FACTS: [(Fact, &str); 3] = [
    (Fact::GraphicsCard, "Graphics card"),
    (Fact::Decoder, "Decoder"),
    (Fact::Encoder, "Encoder"),
];

struct Log {
    folder: Option<PathBuf>,
    system: String,
    /// What was used in this run, by `Fact`.
    facts: [Vec<String>; FACTS.len()],
    written: HashMap<String, u32>,
    /// Lines that could not be written, as when the drive is full.
    unwritten: Vec<String>,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);

fn log() -> MutexGuard<'static, Option<Log>> {
    LOG.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps a log in the data folder from now on, which also gets every panic. `system` names
/// the operating system. Without this, faults go to the console only.
pub fn start_log(data_folder: &Path, system: &str) {
    let mut log = log();
    let hook_is_set = log.is_some();
    let started = log.insert(Log {
        folder: Some(data_folder.to_owned()),
        system: system.to_owned(),
        facts: Default::default(),
        written: HashMap::new(),
        unwritten: Vec::new(),
    });
    started.line(&format!(
        "Clint {} started on {system}",
        env!("CARGO_PKG_VERSION")
    ));
    drop(log);
    if !hook_is_set {
        log_panics();
    }
}

/// Reports a fault that the app goes on after, on the console and in the log. `what` says in
/// fixed words what failed; in the log, everything private is left out of `detail`.
pub fn fault(what: &'static str, detail: impl Display) {
    let detail = detail.to_string();
    eprintln!("{what}: {detail}");
    note(what, &without_private(&detail));
}

/// Like [`fault`], for a file that only the console names.
pub(crate) fn fault_with(what: &'static str, file: &Path, detail: impl Display) {
    let detail = detail.to_string();
    eprintln!("{what} {}: {detail}", file.display());
    note(what, &without_private(&detail));
}

/// Remembers what the film is drawn, decoded or encoded with. `name` is nothing private.
pub(crate) fn uses(fact: Fact, name: &str) {
    if let Some(log) = &mut *log() {
        let known = &mut log.facts[fact as usize];
        if !known.iter().any(|known| known == name) {
            known.push(name.to_owned());
            log.line(&format!("{}: {name}", FACTS[fact as usize].1));
        }
    }
}

/// The text a person can copy and pass on: version, system, graphics card, decoder, encoder
/// and the end of the log. It is in English, for whoever looks into it.
pub fn report() -> String {
    let log = log();
    let mut report = format!("Clint {}\n", env!("CARGO_PKG_VERSION"));
    let Some(log) = &*log else {
        return report;
    };
    let _ = writeln!(report, "System: {}", log.system);
    for (fact, label) in FACTS {
        let used = match &log.facts[fact as usize] {
            used if used.is_empty() => "not used yet".to_owned(),
            used => used.join(", "),
        };
        let _ = writeln!(report, "{label}: {used}");
    }
    let _ = writeln!(report, "\nLog (UTC):");
    let mut lines = Vec::new();
    for file in [OLD_FILE, FILE] {
        let contents = log
            .folder
            .as_ref()
            .and_then(|folder| fs::read(folder.join(file)).ok());
        let contents = contents.unwrap_or_default();
        lines.extend(
            String::from_utf8_lossy(&contents)
                .lines()
                .map(str::to_owned),
        );
    }
    lines.extend(log.unwritten.iter().cloned());
    for line in &lines[lines.len().saturating_sub(REPORTED)..] {
        let _ = writeln!(report, "{line}");
    }
    report
}

fn note(what: &str, detail: &str) {
    if let Some(log) = &mut *log() {
        log.fault(what, detail);
    }
}

impl Log {
    fn fault(&mut self, what: &str, detail: &str) {
        let mut text = format!("{what}: {detail}");
        if let Some((end, _)) = text.char_indices().nth(LONGEST) {
            text.truncate(end);
        }
        let different = self.written.len();
        let times = match self.written.get_mut(&text) {
            Some(times) => times,
            None if different == DIFFERENT => return,
            None => self.written.entry(text.clone()).or_default(),
        };
        *times += 1;
        match *times {
            ..REPEATS => self.line(&text),
            REPEATS => self.line(&format!("{text} (not written again in this run)")),
            _ => {}
        }
    }

    fn line(&mut self, text: &str) {
        let line = format!("{} {text}", now());
        if self.append(&line).is_err() {
            self.unwritten.push(line);
            let surplus = self.unwritten.len().saturating_sub(REPORTED);
            self.unwritten.drain(..surplus);
        }
    }

    fn append(&self, line: &str) -> io::Result<()> {
        let folder = self.folder.as_ref().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(folder)?;
        let file = folder.join(FILE);
        if fs::metadata(&file).is_ok_and(|data| data.len() > LARGEST) {
            fs::rename(&file, folder.join(OLD_FILE))?;
        }
        // In one piece, because a second app may write, too.
        File::options()
            .create(true)
            .append(true)
            .open(&file)?
            .write_all(format!("{line}\n").as_bytes())
    }
}

/// Logs where the app panicked. Of the message only words from the source code are kept: one
/// put together at run time can quote a text of the film.
fn log_panics() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        usual(panic);
        let message = panic.payload().downcast_ref::<&'static str>();
        let message = message.copied().unwrap_or("(message left out)");
        let place = panic.location().map_or_else(String::new, |place| {
            format!(" at {}:{}", in_the_source(place.file()), place.line())
        });
        // The panic may have happened while the log was held.
        if let Ok(mut log) = LOG.try_lock()
            && let Some(log) = &mut *log
        {
            log.fault("panic", &format!("{message}{place}"));
        }
    }));
}

/// The path of a source file from its crate on, without the folders of whoever built it.
fn in_the_source(file: &str) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    let source = parts.iter().rposition(|&part| part == "src");
    let first = source.map_or(parts.len() - 1, |source| source.saturating_sub(1));
    parts[first..].join("/")
}

/// Lets FFmpeg report its errors on the console as usual, and in the log.
pub(crate) fn log_ffmpeg() {
    unsafe { ffmpeg_sys_next::av_log_set_callback(Some(on_ffmpeg_message)) }
}

/// Of a message, the log gets only the pattern with its `%s`: that comes from the source of
/// FFmpeg, while what is filled in may be private. `Arguments` is C's `va_list`, which has
/// another type on each system.
unsafe extern "C" fn on_ffmpeg_message<Arguments>(
    context: *mut c_void,
    level: c_int,
    pattern: *const c_char,
    arguments: Arguments,
) {
    type Callback<Arguments> = unsafe extern "C" fn(*mut c_void, c_int, *const c_char, Arguments);
    let console = ffmpeg_sys_next::av_log_default_callback as *const ();
    unsafe {
        // The bindings give this function the arguments of a callback, so of this one.
        let console: Callback<Arguments> = std::mem::transmute_copy(&console);
        console(context, level, pattern, arguments);
        // The higher bits are a colour.
        if level & 0xff > ffmpeg_sys_next::AV_LOG_ERROR as c_int || pattern.is_null() {
            return;
        }
        let pattern = CStr::from_ptr(pattern).to_string_lossy();
        let pattern = pattern.trim();
        // Pieces of a message, such as "%s", say nothing.
        if pattern.contains(' ') {
            note("FFmpeg", pattern);
        }
    }
}

/// The text without what may be private. It rather leaves out too much: a line ends where a
/// path or a quotation begins, and is dropped where a name without either is in it, because
/// nobody can tell where that begins.
fn without_private(text: &str) -> String {
    let names = user_names();
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let lines: Vec<String> = lines.map(|line| public_part(line, &names)).collect();
    lines.join(" | ")
}

fn public_part(line: &str, names: &[String]) -> String {
    let mut end = line.len();
    let mut at = 0;
    for word in line.split_inclusive(char::is_whitespace) {
        if let Some(private) = private_from(word) {
            end = private.map_or(0, |from| at + from);
            break;
        }
        at += word.len();
    }
    // A name of a file may still follow, whose first words are in front of the path.
    let mut public = line[..end].trim_end().to_owned();
    for name in names {
        public = without_name(&public, name);
    }
    if end < line.len() {
        public.push_str(if public.is_empty() { "…" } else { " …" });
        let rest = &line[end..];
        for reason in REASONS.iter().filter(|reason| rest.contains(*reason)) {
            let _ = write!(public, " {reason}");
        }
        if let Some(code) = os_error(rest) {
            let _ = write!(public, " (os error {code})");
        }
    }
    public
}

/// Where something private begins in a word: `Some(None)` if already in front of it.
fn private_from(word: &str) -> Option<Option<usize>> {
    const OPENING: [char; 9] = ['"', '\'', '`', '“', '„', '”', '‘', '«', '‹'];
    let mut before = None;
    for (at, letter) in word.char_indices() {
        let begins = before.is_none_or(|before: char| !before.is_alphanumeric());
        // The apostrophe of "can't" is no quotation.
        if OPENING.contains(&letter) && begins {
            return Some(Some(at));
        }
        if letter == '/' || letter == '\\' {
            // From the root, from a drive, or a path whose first words may be further ahead.
            return Some(match &word[..at] {
                front if is_drive(front) => Some(at - 2),
                _ if begins => Some(at),
                _ => None,
            });
        }
        before = Some(letter);
    }
    let bare = word.trim_matches(|letter: char| !letter.is_alphanumeric());
    let (stem, extension) = bare.rsplit_once('.')?;
    let is_file = !stem.is_empty()
        && (2..=5).contains(&extension.len())
        && extension.chars().all(|c| c.is_ascii_alphanumeric())
        && extension.chars().any(|c| c.is_ascii_alphabetic());
    is_file.then_some(None)
}

/// Whether the text ends with the letter of a drive, as in `C:`.
fn is_drive(text: &str) -> bool {
    let mut end = text.chars().rev();
    end.next() == Some(':')
        && end
            .next()
            .is_some_and(|letter| letter.is_ascii_alphabetic())
        && end.next().is_none_or(|before| !before.is_alphanumeric())
}

/// The number in "(os error 28)".
fn os_error(text: &str) -> Option<i32> {
    let (_, rest) = text.rsplit_once("(os error ")?;
    rest.split_once(')')?.0.parse().ok()
}

/// What the user is called on this computer.
fn user_names() -> Vec<String> {
    let variables = ["USER", "USERNAME", "LOGNAME"].map(|name| std::env::var(name).ok());
    let homes = ["HOME", "USERPROFILE"].map(|name| {
        let home = PathBuf::from(std::env::var_os(name)?);
        Some(home.file_name()?.to_string_lossy().into_owned())
    });
    let names = variables.into_iter().chain(homes).flatten();
    names.filter(|name| !name.is_empty()).collect()
}

/// The text with every whole word `name` left out.
fn without_name(text: &str, name: &str) -> String {
    let mut left = String::new();
    let mut from = 0;
    for (at, _) in text.match_indices(name) {
        let end = at + name.len();
        let inside = |letter: Option<char>| letter.is_some_and(char::is_alphanumeric);
        if inside(text[..at].chars().next_back()) || inside(text[end..].chars().next()) {
            continue;
        }
        left.push_str(&text[from..at]);
        left.push('…');
        from = end;
    }
    left.push_str(&text[from..]);
    left
}

/// The time as "2027-01-31 18:05:09", in UTC: a time zone would tell where someone lives.
fn now() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let seconds = since.unwrap_or_default().as_secs();
    let (year, month, day) = date(seconds / 86_400);
    let (hour, minute) = (seconds / 3600 % 24, seconds / 60 % 60);
    let second = seconds % 60;
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Year, month and day of a day counted from 1 January 1970.
fn date(mut day: u64) -> (u64, usize, u64) {
    let leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    let mut year = 1970;
    while day >= 365 + u64::from(leap(year)) {
        day -= 365 + u64::from(leap(year));
        year += 1;
    }
    let february = 28 + u64::from(leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
        if day < length {
            break;
        }
        day -= length;
        month += 1;
    }
    (year, month, day + 1)
}
