//! Tells at the start whether the app crashed the last time. While it runs, it keeps a locked
//! file in the data folder, which only a normal end removes. A file that is there without a
//! lock is from a run that ended otherwise.
//!
//! The end of the session, by logging out or shutting down, also ends the app without a word.
//! So the file names the session, and one from another session is no crash.

use crate::log;
use std::fs::{self, File, TryLockError};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

const FOLDER: &str = "runs";
const EXTENSION: &str = "run";
/// The line of a run that went well for a while after its start.
const SETTLED: &str = "settled";

/// How the app ended the last time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastRun {
    /// As it should, or with the session of the user.
    Ended,
    Crashed,
    /// It crashed again and again soon after its start. The project may be the reason, so it
    /// should not be opened by itself, see `Editor::start_anew`.
    KeptCrashing,
}

struct Run {
    path: PathBuf,
    /// Locked as long as the app runs.
    file: File,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

fn run() -> MutexGuard<'static, Option<Run>> {
    RUN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Notes in the data folder that the app runs, until `end_run`, and says how it ended the
/// last time. A crash is told once only, and its reason goes to the log.
pub fn begin_run(data_folder: &Path) -> LastRun {
    let folder = data_folder.join(FOLDER);
    let crashes = crashes_before(&folder);
    match note(&folder, crashes) {
        Ok(noted) => {
            system::watch(&noted);
            *run() = Some(noted);
        }
        Err(error) => log::fault_with("cannot write in", &folder, error),
    }
    match crashes {
        0 => LastRun::Ended,
        1 => LastRun::Crashed,
        _ => LastRun::KeptCrashing,
    }
}

/// The app has been running for a while with its project open. A crash from now on is not
/// blamed on opening it.
pub fn run_settled() {
    if let Some(run) = &mut *run() {
        let _ = writeln!(run.file, "{SETTLED}");
    }
}

/// The app ends as it should.
pub fn end_run() {
    if let Some(run) = run().take() {
        let _ = fs::remove_file(&run.path);
        // Stays open: a crash on the way out is still noted in it, and must not get into
        // another file that has taken its number.
        std::mem::forget(run.file);
    }
}

fn note(folder: &Path, crashes: u32) -> std::io::Result<Run> {
    fs::create_dir_all(folder)?;
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let nanos = since.unwrap_or_default().as_nanos();
    let path = folder.join(format!("{}-{nanos}.{EXTENSION}", std::process::id()));
    // Windows locks no file that can only be appended to.
    let mut options = File::options();
    options.read(true).append(true).create_new(true);
    let mut file = options.open(&path)?;
    // Without a lock every run would look like a crash to the next one.
    if let Err(error) = file.try_lock() {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(error.into());
    }
    let (computer, user) = system::session();
    write!(file, "{computer}\n{user}\n{crashes}\n")?;
    Ok(Run { path, file })
}

/// How many runs in a row have crashed until now, all but the first soon after their start.
/// Removes what they left.
fn crashes_before(folder: &Path) -> u32 {
    let mut crashes = 0;
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != EXTENSION) {
            continue;
        }
        let Ok(mut file) = File::options().read(true).write(true).open(&path) else {
            continue;
        };
        match file.try_lock() {
            Ok(()) => {}
            // Another app is running.
            Err(TryLockError::WouldBlock | TryLockError::Error(_)) => continue,
        }
        let mut left = String::new();
        let read = file.read_to_string(&mut left);
        // Told once only: what cannot be removed is not told at all.
        if fs::remove_file(&path).is_ok() && read.is_ok() {
            crashes = crashes.max(crashes_until(&left));
        }
    }
    crashes
}

/// The same for what one run left: 0 if it ended with its session.
fn crashes_until(left: &str) -> u32 {
    let mut lines = left.lines();
    let mut next = || lines.next().unwrap_or_default();
    let (computer, user, before) = (next(), next(), next());
    let Ok(before) = before.parse::<u32>() else {
        // Its first moment was its last.
        return 0;
    };
    let now = system::session();
    // The app does not learn the user's session from everywhere it is started.
    let same_user = user.is_empty() || now.1.is_empty() || user == now.1;
    if computer != now.0 || !same_user {
        return 0;
    }
    let rest: Vec<&str> = lines.collect();
    let reason = rest.iter().find(|&&line| line != SETTLED);
    log::fault(
        "the last run ended unexpectedly",
        reason.unwrap_or(&"no reason noted"),
    );
    if rest.contains(&SETTLED) {
        1
    } else {
        before.saturating_add(1)
    }
}

/// Signals end the app without a word, so they note the reason of a crash in the file, or
/// remove it when somebody asks the app to end.
#[cfg(unix)]
mod system {
    use super::Run;
    use std::ffi::{CString, c_int, c_void};
    use std::mem::MaybeUninit;
    use std::os::fd::AsRawFd as _;
    use std::os::unix::ffi::OsStrExt as _;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicPtr, Ordering};

    const CRASHES: [(c_int, &[u8]); 5] = [
        (libc::SIGSEGV, b"SIGSEGV\n"),
        (libc::SIGBUS, b"SIGBUS\n"),
        (libc::SIGILL, b"SIGILL\n"),
        (libc::SIGFPE, b"SIGFPE\n"),
        (libc::SIGABRT, b"SIGABRT\n"),
    ];
    const REQUESTS: [c_int; 3] = [libc::SIGTERM, libc::SIGHUP, libc::SIGINT];

    struct Watched {
        path: CString,
        file: c_int,
        /// What was done about the `CRASHES` before.
        usual: [libc::sigaction; CRASHES.len()],
    }

    /// Set once and never freed, because a signal can come at any time.
    static WATCHED: AtomicPtr<Watched> = AtomicPtr::new(null_mut());

    /// The start of the computer and the session of the user, as far as they are known.
    pub fn session() -> (String, String) {
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id");
        let user = std::env::var("XDG_SESSION_ID");
        let line = |text: String| text.lines().next().unwrap_or_default().to_owned();
        (
            boot.map(line).unwrap_or_default(),
            user.map(line).unwrap_or_default(),
        )
    }

    pub fn watch(run: &Run) {
        let Ok(path) = CString::new(run.path.as_os_str().as_bytes()) else {
            return;
        };
        if !WATCHED.load(Ordering::Acquire).is_null() {
            return;
        }
        // Asking for what is set now cannot fail for these signals.
        let usual = CRASHES.map(|(signal, _)| unsafe { set(signal, null()) });
        let watched = Box::new(Watched {
            path,
            file: run.file.as_raw_fd(),
            usual,
        });
        WATCHED.store(Box::into_raw(watched), Ordering::Release);
        for (signal, _) in CRASHES {
            unsafe { set(signal, &action(on_crash)) };
        }
        for signal in REQUESTS {
            unsafe {
                // Whoever started the app may want it to outlive the terminal.
                if set(signal, null()).sa_sigaction == libc::SIG_DFL {
                    set(signal, &action(on_request));
                }
            }
        }
    }

    type Handler = extern "C" fn(c_int, *mut libc::siginfo_t, *mut c_void);

    fn action(handler: Handler) -> libc::sigaction {
        // All zero is a valid value: no signals blocked, no flags.
        let mut action: libc::sigaction = unsafe { MaybeUninit::zeroed().assume_init() };
        action.sa_sigaction = handler as *const () as usize;
        // The stack may be what overflowed.
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        action
    }

    /// Sets what is done about a signal, unless null, and returns what was done before.
    unsafe fn set(signal: c_int, action: *const libc::sigaction) -> libc::sigaction {
        unsafe {
            let mut before = MaybeUninit::zeroed();
            libc::sigaction(signal, action, before.as_mut_ptr());
            before.assume_init()
        }
    }

    // Both handlers may only do what is safe at any point of the program: no memory is
    // allocated and nothing locked.

    extern "C" fn on_crash(signal: c_int, info: *mut libc::siginfo_t, _: *mut c_void) {
        unsafe {
            let Some(watched) = WATCHED.load(Ordering::Acquire).as_ref() else {
                return;
            };
            for ((crash, name), usual) in CRASHES.iter().zip(&watched.usual) {
                if *crash == signal {
                    libc::write(watched.file, name.as_ptr().cast(), name.len());
                    libc::sigaction(signal, usual, null_mut());
                }
            }
            // A faulty instruction runs again after this and now crashes as usual. A signal
            // that was sent has to be sent again.
            if (*info).si_code <= 0 {
                libc::raise(signal);
            }
        }
    }

    extern "C" fn on_request(signal: c_int, _: *mut libc::siginfo_t, _: *mut c_void) {
        unsafe {
            if let Some(watched) = WATCHED.load(Ordering::Acquire).as_ref() {
                libc::unlink(watched.path.as_ptr());
            }
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
}

#[cfg(windows)]
mod system {
    use super::Run;
    use std::os::windows::io::AsRawHandle as _;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicPtr, Ordering};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_QUERY, TOKEN_STATISTICS, TokenStatistics,
    };
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    use windows_sys::Win32::System::Diagnostics::Debug::{
        EXCEPTION_POINTERS, SetUnhandledExceptionFilter,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    static FILE: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

    /// Nothing about the computer, because Windows goes on with its old start after most
    /// shutdowns. The number of the logon is another one each time.
    pub fn session() -> (String, String) {
        let mut statistics = TOKEN_STATISTICS::default();
        let size = size_of::<TOKEN_STATISTICS>() as u32;
        let known = unsafe {
            let mut token = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Default::default();
            }
            let statistics = (&raw mut statistics).cast();
            let known = GetTokenInformation(token, TokenStatistics, statistics, size, &mut 0);
            CloseHandle(token);
            known != 0
        };
        let logon = statistics.AuthenticationId;
        let logon = known.then(|| format!("{:x}-{:x}", logon.HighPart, logon.LowPart));
        (String::new(), logon.unwrap_or_default())
    }

    pub fn watch(run: &Run) {
        FILE.store(run.file.as_raw_handle(), Ordering::Release);
        unsafe { SetUnhandledExceptionFilter(Some(on_crash)) };
    }

    /// Notes the code of the exception without allocating memory, which may be damaged.
    unsafe extern "system" fn on_crash(crash: *const EXCEPTION_POINTERS) -> i32 {
        let mut line = *b"exception 0x00000000\n";
        unsafe {
            let code = (*(*crash).ExceptionRecord).ExceptionCode as u32;
            for (index, digit) in line[12..20].iter_mut().enumerate() {
                *digit = b"0123456789ABCDEF"[(code >> (28 - 4 * index) & 0xf) as usize];
            }
            let file = FILE.load(Ordering::Acquire);
            WriteFile(file, line.as_ptr(), line.len() as u32, &mut 0, null_mut());
        }
        // EXCEPTION_CONTINUE_SEARCH: the app crashes as usual.
        0
    }
}
