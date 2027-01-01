//! MCP in the open window (ADR 0004). The host starts `clint --mcp`; that bridge talks to
//! the window over a local socket and does not open the project. MCP stays off until the
//! person turns it on. Reading does not change the film. Every change waits until the
//! person accepts it in the window.

use crate::mcp_change::{self, ChangeRequest};
use editor::{Background, ClipKind, Colours, Edit, Editor, Layout, ShownPart, TextFont, TextStyle};
use rmcp::{
    ErrorData, ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
    transport::stdio,
};
use rust_i18n::t;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// A change an agent wants. The film stays as it is until the person answers.
pub struct Ask {
    pub request: ChangeRequest,
    /// The playhead when it was asked for, which the person was told.
    pub playhead: Duration,
    /// What the window shows before the person accepts or refuses.
    pub consent: String,
    pub reply: oneshot::Sender<Verdict>,
}

impl Ask {
    /// The edit to carry out once the person accepts, for a film laid out as `layout`.
    /// It is made anew from what was asked, so that only what that names changes, and
    /// not what was changed while the person read the question.
    pub fn edit(&self, editor: &mut Editor) -> Result<Edit, String> {
        mcp_change::edit_for(&self.request, editor, self.playhead)
    }
}

/// What the person answered, or what became of an accepted change.
#[derive(Debug)]
pub enum Verdict {
    Accepted,
    Refused,
    Failed(String),
}

/// The editor the window holds, if graphics work.
pub type SharedEditor = Option<Arc<Mutex<Editor>>>;

/// The playhead in milliseconds, shared with the MCP server.
pub type SharedPlayhead = Arc<AtomicU64>;

/// The MCP server of the open window, while the person has turned MCP on.
pub struct WindowMcp {
    stop: Arc<AtomicBool>,
    cancel: CancellationToken,
    thread: Option<JoinHandle<()>>,
    /// Dropped with the server, so a waiting change is refused.
    _asks: Sender<Ask>,
}

impl WindowMcp {
    /// Listens for the stdio bridge. Fails if the socket cannot be made, or if another
    /// window already has MCP on. The receiver brings each change to the window.
    pub fn start(
        editor: SharedEditor,
        playhead: SharedPlayhead,
    ) -> Result<(WindowMcp, Receiver<Ask>), String> {
        WindowMcp::listen_at(socket_path(), editor, playhead)
    }

    fn listen_at(
        path: Option<PathBuf>,
        editor: SharedEditor,
        playhead: SharedPlayhead,
    ) -> Result<(WindowMcp, Receiver<Ask>), String> {
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = CancellationToken::new();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (asks, asked) = mpsc::channel();
        let thread_stop = Arc::clone(&stop);
        let thread_cancel = cancel.clone();
        let thread_asks = asks.clone();
        let thread = thread::Builder::new()
            .name("clint-mcp".into())
            .spawn(move || {
                listen(
                    path,
                    editor,
                    playhead,
                    thread_asks,
                    thread_stop,
                    thread_cancel,
                    ready_tx,
                )
            })
            .map_err(|error| error.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok((
                WindowMcp {
                    stop,
                    cancel,
                    thread: Some(thread),
                    _asks: asks,
                },
                asked,
            )),
            Ok(Err(error)) => {
                stop.store(true, Ordering::SeqCst);
                cancel.cancel();
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                stop.store(true, Ordering::SeqCst);
                cancel.cancel();
                let _ = thread.join();
                Err(t!("mcp_did_not_start").into_owned())
            }
        }
    }
}

impl Drop for WindowMcp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.cancel.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        remove_socket();
    }
}

/// `clint --mcp`: the stdio bridge. `None` if the program was started for something else.
pub fn bridge() -> Option<i32> {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next()? != "--mcp" {
        return None;
    }
    Some(run_bridge())
}

fn run_bridge() -> i32 {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            editor::fault("cannot start MCP", error);
            return 1;
        }
    };
    runtime.block_on(async {
        match connect().await {
            Ok(stream) => {
                if let Err(error) = forward(stream).await {
                    editor::fault("MCP bridge", error);
                    1
                } else {
                    0
                }
            }
            Err(_) => refuse().await,
        }
    })
}

async fn refuse() -> i32 {
    let server = ClintServer::refusing();
    match server.serve(stdio()).await {
        Ok(running) => {
            let _ = running.waiting().await;
            0
        }
        Err(error) => {
            editor::fault("MCP bridge", error);
            1
        }
    }
}

fn listen(
    path: Option<PathBuf>,
    editor: SharedEditor,
    playhead: SharedPlayhead,
    asks: Sender<Ask>,
    stop: Arc<AtomicBool>,
    cancel: CancellationToken,
    ready: mpsc::Sender<Result<(), String>>,
) {
    // One thread: requests are taken up in the order they came, which is the order the
    // person is asked in.
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = ready.send(Err(error.to_string()));
            return;
        }
    };
    runtime.block_on(async move {
        if let Err(error) = serve_window(path, editor, playhead, asks, stop, cancel, ready).await {
            editor::fault("MCP", error);
        }
    });
}

#[derive(Clone)]
struct ClintServer {
    editor: SharedEditor,
    playhead: SharedPlayhead,
    asks: Option<Sender<Ask>>,
    refuse: bool,
    /// Cancelled when the window stops listening.
    stopping: CancellationToken,
}

impl ClintServer {
    fn reading(
        editor: SharedEditor,
        playhead: SharedPlayhead,
        asks: Sender<Ask>,
        stopping: CancellationToken,
    ) -> Self {
        Self {
            editor,
            playhead,
            asks: Some(asks),
            refuse: false,
            stopping,
        }
    }

    fn refusing() -> Self {
        Self {
            editor: None,
            playhead: Arc::new(AtomicU64::new(0)),
            asks: None,
            refuse: true,
            stopping: CancellationToken::new(),
        }
    }
}

/// A translated tool description that the MCP macros can keep.
fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn read_project_description() -> &'static str {
    static TEXT: OnceLock<&'static str> = OnceLock::new();
    TEXT.get_or_init(|| leaked(t!("mcp_tool_read_project").into_owned()))
}

fn change_film_description() -> &'static str {
    static TEXT: OnceLock<&'static str> = OnceLock::new();
    TEXT.get_or_init(|| leaked(t!("mcp_tool_change_film").into_owned()))
}

#[tool_router]
impl ClintServer {
    /// Reads what is in the film of the open project. Does not change it.
    #[tool(name = "read_project", description = read_project_description())]
    fn read_project(&self) -> Result<CallToolResult, ErrorData> {
        if self.refuse {
            return Ok(CallToolResult::error(vec![ContentBlock::text(
                t!("mcp_refused").into_owned(),
            )]));
        }
        let Some(editor) = &self.editor else {
            return Ok(CallToolResult::error(vec![ContentBlock::text(
                t!("error_graphics").into_owned(),
            )]));
        };
        let layout = lock(editor).layout();
        let playhead = Duration::from_millis(self.playhead.load(Ordering::SeqCst));
        let body = serde_json::to_string_pretty(&snapshot(&layout, playhead))
            .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        Ok(CallToolResult::success(vec![ContentBlock::text(body)]))
    }

    /// Asks the person to accept a change. The film is not changed here.
    #[tool(name = "change_film", description = change_film_description())]
    async fn change_film(
        &self,
        Parameters(request): Parameters<ChangeRequest>,
    ) -> Result<CallToolResult, ErrorData> {
        if self.refuse {
            return Ok(refused_mcp());
        }
        let Some(editor) = &self.editor else {
            return Ok(CallToolResult::error(vec![ContentBlock::text(
                t!("error_graphics").into_owned(),
            )]));
        };
        let Some(asks) = &self.asks else {
            return Ok(refused_mcp());
        };
        let playhead = Duration::from_millis(self.playhead.load(Ordering::SeqCst));
        let asked = mcp_change::asked(&request, &mut lock(editor), playhead);
        let consent = match asked {
            Ok((_, consent)) => consent,
            Err(reason) => return Ok(CallToolResult::error(vec![ContentBlock::text(reason)])),
        };
        let (reply, mut answer) = oneshot::channel();
        if asks
            .send(Ask {
                request,
                playhead,
                consent,
                reply,
            })
            .is_err()
        {
            return Ok(refused_mcp());
        }
        let verdict = tokio::select! {
            biased;
            verdict = &mut answer => verdict,
            // The window no longer listens. It may still be carrying the change out.
            () = self.stopping.cancelled() => {
                let late = tokio::time::timeout(LAST_ANSWER, answer).await;
                Ok(late.ok().and_then(Result::ok).unwrap_or(Verdict::Refused))
            }
        };
        match verdict.unwrap_or(Verdict::Refused) {
            Verdict::Accepted => Ok(CallToolResult::success(vec![ContentBlock::text(
                t!("mcp_change_accepted").into_owned(),
            )])),
            Verdict::Refused => Ok(CallToolResult::error(vec![ContentBlock::text(
                t!("mcp_change_refused").into_owned(),
            )])),
            Verdict::Failed(reason) => Ok(CallToolResult::error(vec![ContentBlock::text(reason)])),
        }
    }
}

/// How long an accepted change may still take to say how it went, once the window stops
/// listening.
const LAST_ANSWER: Duration = Duration::from_millis(500);

/// How long the sessions then have to send their answers.
const LAST_SENDING: Duration = Duration::from_secs(3);

/// Lets the sessions send what they still owe, before the runtime ends them.
async fn finish(mut sessions: tokio::task::JoinSet<()>) {
    let all = async { while sessions.join_next().await.is_some() {} };
    let _ = tokio::time::timeout(LAST_SENDING, all).await;
}

fn refused_mcp() -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(t!("mcp_refused").into_owned())])
}

#[tool_handler]
impl ServerHandler for ClintServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(t!("mcp_instructions").into_owned())
    }
}

fn snapshot(layout: &Layout, playhead: Duration) -> serde_json::Value {
    json!({
        "playhead_ms": millis(playhead),
        "length_ms": millis(layout.length),
        "aspect_ratio": layout.aspect_ratio,
        "clips": layout.clips.iter().map(|clip| {
            let (kind, source, title) = match &clip.kind {
                ClipKind::Video { source } => ("video", Some(path_text(source)), None),
                ClipKind::Photo { source } => ("photo", Some(path_text(source)), None),
                ClipKind::TitleCard(card) => ("title_card", None, Some(card.text.clone())),
            };
            let mut listed = json!({
                "id": clip.id.number(),
                "kind": kind,
                "source": source,
                "title": title,
                "start_ms": millis(clip.start),
                "length_ms": millis(clip.length),
            });
            if let ClipKind::TitleCard(card) = &clip.kind {
                listed["background"] = json!(card.background);
                listed["animation"] = json!(card.animation);
                list_look(&mut listed, card.style, card.colours, card.font);
            }
            // What `set_shown_part` changes; a title card has none.
            if clip.source().is_some() {
                listed["part"] = json!(shares(clip.shown));
                listed["rotation_degrees"] = json!(u32::from(clip.rotation) * 90);
                // As the source is meant to be seen, before the rotation.
                listed["picture_size"] = json!(clip.shape.map(|size| [size.width, size.height]));
                listed["borders"] = json!(clip.borders);
            }
            // What `set_levels` changes, in the words it takes; only videos bring sound.
            if matches!(clip.kind, ClipKind::Video { .. }) {
                listed["volume"] = json!(clip.levels.volume);
                list_fades(&mut listed, clip.levels.fade_in, clip.levels.fade_out);
                listed["even_loudness"] = json!(clip.levels.even);
                listed["noise"] = json!(clip.levels.noise);
            }
            // What `set_movement` changes, in the words it takes.
            if matches!(clip.kind, ClipKind::Photo { .. }) {
                listed["movement"] = match clip.movement {
                    Some(movement) => json!(movement),
                    None => json!("none"),
                };
            }
            listed
        }).collect::<Vec<_>>(),
        "sounds": layout.sounds.iter().map(|sound| {
            let mut listed = json!({
                "id": sound.id.number(),
                "source": path_text(&sound.source),
                "clip": sound.clip.map(|clip| clip.number()),
                "comment": sound.comment,
                "even_loudness": sound.levels.even,
                "start_ms": millis(sound.start),
                "length_ms": millis(sound.length),
                "noise": sound.levels.noise,
                "volume": sound.levels.volume,
            });
            list_fades(&mut listed, sound.levels.fade_in, sound.levels.fade_out);
            // A comment is speech itself and has no such switch.
            if !sound.comment {
                listed["quieter_during_speech"] = json!(sound.levels.quieter_during_speech);
            }
            listed
        }).collect::<Vec<_>>(),
        "texts": layout.texts.iter().map(|text| {
            let mut listed = json!({
                "id": text.id.number(),
                "clip": text.clip.number(),
                "words": text.text.words,
                "animation": text.text.animation,
                "start_ms": millis(text.start),
                "length_ms": millis(text.text.length),
                "from_sound": text.from_sound.map(|sound| sound.number()),
                "from_clip": text.from_clip.map(|clip| clip.number()),
                "from_speech": text.from_speech,
                // It moves and is deleted with the comment `from_sound`, not with `clip`.
                "with_comment": text.with_comment,
                // Null where the style places it.
                "position_x": text.text.position.map(|[x, _]| x),
                "position_y": text.text.position.map(|[_, y]| y),
                "scale": text.text.scale,
                "opacity": text.text.opacity,
                "fade_in_ms": millis(text.text.fade_in),
                "fade_out_ms": millis(text.text.fade_out),
            });
            list_look(&mut listed, text.text.style, text.text.colours, text.text.font);
            listed
        }).collect::<Vec<_>>(),
        "overlays": layout.overlays.iter().map(|overlay| {
            let mut listed = json!({
                "id": overlay.id.number(),
                "clip": overlay.clip.number(),
                "source": path_text(&overlay.source),
                "start_ms": millis(overlay.start),
                "length_ms": millis(overlay.settings.length),
            });
            // What `set_overlay` changes; only a video is heard.
            if !overlay.photo {
                listed["volume"] = json!(overlay.settings.volume);
            }
            list_fades(&mut listed, overlay.settings.fade_in, overlay.settings.fade_out);
            listed
        }).collect::<Vec<_>>(),
        // Each goes by the number of the clip it is behind.
        "transitions": layout.clips.iter().zip(layout.clips.iter().skip(1)).filter_map(|(clip, next)| {
            let transition = clip.transition?;
            Some(json!({
                "id": clip.id.number(),
                "kind": transition.kind,
                "start_ms": millis(next.start),
                "length_ms": millis(transition.length),
            }))
        }).collect::<Vec<_>>(),
    })
}

fn list_fades(listed: &mut serde_json::Value, fade_in: Duration, fade_out: Duration) {
    listed["fade_in_ms"] = json!(millis(fade_in));
    listed["fade_out_ms"] = json!(millis(fade_out));
}

/// A shown part as the numbers an agent gives for it. The editor keeps four decimals.
fn shares(part: ShownPart) -> [f64; 4] {
    part.fractions()
        .map(|share| (f64::from(share) * 10_000.0).round() / 10_000.0)
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// How words look, in the terms `set_text` and `set_title_card` take. A colour is null
/// where the style's own is shown.
fn list_look(listed: &mut serde_json::Value, style: TextStyle, colours: Colours, font: TextFont) {
    listed["style"] = json!(style);
    listed["font"] = json!(font);
    listed["text_colour"] = json!(colours.text);
    listed["text_background"] = match colours.background {
        None => serde_json::Value::Null,
        Some(Background::Without) => json!("none"),
        Some(Background::Colour(colour)) => json!(colour),
    };
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where the window and the bridge meet. Only this user can reach it.
fn socket_path() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
            Some(PathBuf::from(runtime).join("clint").join("mcp.sock"))
        } else {
            Some(dirs::data_dir()?.join("clint").join("mcp.sock"))
        }
    }
    #[cfg(windows)]
    {
        Some(PathBuf::from(format!(
            r"\\.\pipe\clint-mcp-{}",
            windows_user::sid_text().ok()?
        )))
    }
}

fn remove_socket() {
    #[cfg(unix)]
    if let Some(path) = socket_path() {
        let _ = std::fs::remove_file(path);
    }
}

// --- Unix socket ------------------------------------------------------------------

#[cfg(unix)]
async fn serve_window(
    path: Option<PathBuf>,
    editor: SharedEditor,
    playhead: SharedPlayhead,
    asks: Sender<Ask>,
    stop: Arc<AtomicBool>,
    cancel: CancellationToken,
    ready: mpsc::Sender<Result<(), String>>,
) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    use tokio::net::UnixListener;

    let path = match path {
        Some(path) => path,
        None => {
            let error = t!("mcp_no_socket").into_owned();
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    if let Some(folder) = path.parent()
        && let Err(error) = std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)))
    {
        let error = error.to_string();
        let _ = ready.send(Err(error.clone()));
        return Err(error);
    }
    if path.exists() {
        if tokio::net::UnixStream::connect(&path).await.is_ok() {
            let error = t!("mcp_already_on").into_owned();
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
        let _ = std::fs::remove_file(&path);
    }
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(error) => {
            let error = error.to_string();
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    if let Err(error) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)) {
        let _ = std::fs::remove_file(&path);
        let error = error.to_string();
        let _ = ready.send(Err(error.clone()));
        return Err(error);
    }
    let _ = ready.send(Ok(()));
    let mut sessions = tokio::task::JoinSet::new();
    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        tokio::select! {
            _ = cancel.cancelled() => break,
            accepted = listener.accept() => {
                let (stream, _) = accepted.map_err(|error| error.to_string())?;
                if !same_user(&stream) {
                    continue;
                }
                let server = ClintServer::reading(
                    editor.clone(),
                    playhead.clone(),
                    asks.clone(),
                    cancel.clone(),
                );
                // A finished session must not cancel the window's listener.
                let session = cancel.child_token();
                sessions.spawn(async move {
                    if let Ok(running) = server.serve_with_ct(stream, session).await {
                        let _ = running.waiting().await;
                    }
                });
            }
        }
    }
    // Nobody new can come while the last answers are sent.
    drop(listener);
    let _ = std::fs::remove_file(&path);
    finish(sessions).await;
    Ok(())
}

#[cfg(unix)]
fn same_user(stream: &tokio::net::UnixStream) -> bool {
    stream
        .peer_cred()
        .ok()
        .is_some_and(|cred| cred.uid() == current_uid())
}

#[cfg(unix)]
fn current_uid() -> u32 {
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: geteuid has no arguments and always succeeds.
    unsafe { geteuid() }
}

#[cfg(unix)]
async fn connect() -> std::io::Result<tokio::net::UnixStream> {
    let path = socket_path().ok_or_else(|| std::io::Error::other("no MCP socket"))?;
    tokio::net::UnixStream::connect(path).await
}

#[cfg(unix)]
async fn forward(stream: tokio::net::UnixStream) -> std::io::Result<()> {
    copy_stdio(stream).await
}

// --- Windows named pipe -----------------------------------------------------------

#[cfg(windows)]
async fn serve_window(
    path: Option<PathBuf>,
    editor: SharedEditor,
    playhead: SharedPlayhead,
    asks: Sender<Ask>,
    stop: Arc<AtomicBool>,
    cancel: CancellationToken,
    ready: mpsc::Sender<Result<(), String>>,
) -> Result<(), String> {
    let name = match path {
        Some(path) => path.to_string_lossy().into_owned(),
        None => {
            let error = t!("mcp_no_pipe").into_owned();
            let _ = ready.send(Err(error.clone()));
            return Err(error);
        }
    };
    let mut sessions = tokio::task::JoinSet::new();
    let mut first = true;
    let mut ready = Some(ready);
    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let server = match windows_user::create_pipe(&name, first) {
            Ok(server) => server,
            Err(error) => {
                let error = error.to_string();
                if let Some(ready) = ready.take() {
                    let _ = ready.send(Err(error.clone()));
                }
                return Err(error);
            }
        };
        first = false;
        if let Some(ready) = ready.take() {
            let _ = ready.send(Ok(()));
        }
        tokio::select! {
            _ = cancel.cancelled() => break,
            connected = server.connect() => {
                connected.map_err(|error| error.to_string())?;
                if !windows_user::same_user(&server) {
                    continue;
                }
                let handler = ClintServer::reading(
                    editor.clone(),
                    playhead.clone(),
                    asks.clone(),
                    cancel.clone(),
                );
                // A finished session must not cancel the window's listener.
                let session = cancel.child_token();
                sessions.spawn(async move {
                    if let Ok(running) = handler.serve_with_ct(server, session).await {
                        let _ = running.waiting().await;
                    }
                });
            }
        }
    }
    finish(sessions).await;
    Ok(())
}

#[cfg(windows)]
async fn connect() -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    let name = socket_path().ok_or_else(|| std::io::Error::other("no MCP pipe"))?;
    tokio::net::windows::named_pipe::ClientOptions::new().open(name)
}

#[cfg(windows)]
async fn forward(stream: tokio::net::windows::named_pipe::NamedPipeClient) -> std::io::Result<()> {
    copy_stdio(stream).await
}

async fn copy_stdio<S>(mut stream: S) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut stdio = tokio::io::join(tokio::io::stdin(), tokio::io::stdout());
    tokio::io::copy_bidirectional(&mut stdio, &mut stream).await?;
    Ok(())
}

#[cfg(windows)]
mod windows_user {
    use rust_i18n::t;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use tokio::net::windows::named_pipe::NamedPipeServer;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    pub fn sid_text() -> Result<String, String> {
        let sid = current_sid()?;
        sid_to_string(&sid)
    }

    pub fn create_pipe(name: &str, first: bool) -> std::io::Result<NamedPipeServer> {
        let sddl = format!(
            "D:P(A;;GA;;;{})",
            sid_text().map_err(std::io::Error::other)?
        );
        let mut descriptor = std::ptr::null_mut();
        let wide: Vec<u16> = OsStr::new(&sddl).encode_wide().chain(Some(0)).collect();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut attributes = windows_sys::Win32::Security::SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<windows_sys::Win32::Security::SECURITY_ATTRIBUTES>()
                as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let created = unsafe {
            tokio::net::windows::named_pipe::ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(
                    name,
                    &mut attributes as *mut _ as *mut std::ffi::c_void,
                )
        };
        unsafe {
            LocalFree(descriptor as _);
        }
        created
    }

    pub fn same_user(server: &NamedPipeServer) -> bool {
        let mut pid = 0u32;
        let handle = server.as_raw_handle() as HANDLE;
        if unsafe { GetNamedPipeClientProcessId(handle, &mut pid) } == 0 {
            return false;
        }
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return false;
        }
        let theirs = token_sid(process);
        unsafe {
            CloseHandle(process);
        }
        match (current_sid(), theirs) {
            (Ok(ours), Ok(theirs)) => ours == theirs,
            _ => false,
        }
    }

    fn current_sid() -> Result<Vec<u8>, String> {
        token_sid(unsafe { GetCurrentProcess() })
    }

    fn token_sid(process: HANDLE) -> Result<Vec<u8>, String> {
        let mut token = std::ptr::null_mut();
        if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
            return Err(t!("mcp_cannot_read_user").into_owned());
        }
        let mut needed = 0u32;
        unsafe {
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut needed);
        }
        let mut buffer = vec![0u8; needed as usize];
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                buffer.as_mut_ptr() as *mut _,
                needed,
                &mut needed,
            )
        };
        unsafe {
            CloseHandle(token);
        }
        if ok == 0 {
            return Err(t!("mcp_cannot_read_user").into_owned());
        }
        let user = unsafe { &*(buffer.as_ptr() as *const TOKEN_USER) };
        let sid = user.User.Sid;
        let length = unsafe { windows_sys::Win32::Security::GetLengthSid(sid) } as usize;
        let mut bytes = vec![0u8; length];
        unsafe {
            std::ptr::copy_nonoverlapping(sid as *const u8, bytes.as_mut_ptr(), length);
        }
        Ok(bytes)
    }

    fn sid_to_string(sid: &[u8]) -> Result<String, String> {
        let mut wide = std::ptr::null_mut();
        let ok = unsafe { ConvertSidToStringSidW(sid.as_ptr() as *mut _, &mut wide) };
        if ok == 0 {
            return Err(t!("mcp_cannot_name_user").into_owned());
        }
        let mut length = 0;
        unsafe {
            while *wide.add(length) != 0 {
                length += 1;
            }
        }
        let text = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(wide, length) });
        unsafe {
            LocalFree(wide as _);
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor::{Edit, Item, TitleCard, Transition, TransitionKind};

    fn asked_for(editor: &mut Editor, request: serde_json::Value) -> (Edit, String) {
        let request: ChangeRequest = serde_json::from_value(request).unwrap();
        mcp_change::asked(&request, editor, Duration::ZERO).unwrap()
    }

    /// A change that waits for the person, asked for as an agent does.
    fn waiting(editor: &mut Editor, request: serde_json::Value) -> Ask {
        let request: ChangeRequest = serde_json::from_value(request).unwrap();
        let playhead = Duration::ZERO;
        let (_, consent) = mcp_change::asked(&request, editor, playhead).unwrap();
        let (reply, _) = oneshot::channel();
        Ask {
            request,
            playhead,
            consent,
            reply,
        }
    }

    fn accept(editor: &mut Editor, ask: &Ask) {
        let edit = ask.edit(editor).unwrap();
        editor.apply(edit).unwrap();
    }

    #[test]
    fn an_accepted_change_leaves_what_was_changed_meanwhile() {
        let mut editor = Editor::new().unwrap();
        let playhead = Duration::ZERO;
        let card = TitleCard::default();
        editor
            .apply(Edit::InsertTitleCard { playhead, card })
            .unwrap();
        let text = editor::Text {
            words: "Hello".into(),
            ..Default::default()
        };
        editor.apply(Edit::AddText { at: playhead, text }).unwrap();
        let clip = editor.layout().clips[0].id.number();
        let text = editor.layout().texts[0].id.number();
        let picture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../editor/tests/reference")
            .join(REFERENCE);
        let at = Duration::ZERO;
        editor
            .apply(Edit::AddOverlay {
                path: picture.clone(),
                at,
            })
            .unwrap();
        editor.apply(Edit::AddMedia(picture)).unwrap();
        let photo = editor.layout().clips[1].id.number();
        let overlay = editor.layout().overlays[0].id.number();

        // Several wait at once: each names one thing.
        let changes = [
            json!({"kind": "set_text", "text": text, "font": "serif"}),
            json!({"kind": "set_text", "text": text, "text_colour": [1, 2, 3]}),
            json!({"kind": "set_title_card", "clip": clip, "font": "rounded"}),
            json!({"kind": "set_title_card", "clip": clip, "background": [4, 5, 6]}),
            json!({"kind": "set_overlay", "overlay": overlay, "opacity": 50}),
            json!({"kind": "set_overlay", "overlay": overlay, "size": 0.5}),
            json!({"kind": "set_adjustments", "clip": photo, "brightness": 10}),
            json!({"kind": "set_adjustments", "clip": photo, "contrast": 20}),
        ];
        let asks: Vec<Ask> = (changes.into_iter())
            .map(|change| waiting(&mut editor, change))
            .collect();
        for ask in &asks {
            accept(&mut editor, ask);
        }

        let layout = editor.layout();
        let text = &layout.texts[0].text;
        assert_eq!(text.font, TextFont::Serif);
        assert_eq!(text.colours.text, Some([1, 2, 3]));
        let ClipKind::TitleCard(card) = &layout.clips[0].kind else {
            panic!("no card");
        };
        assert_eq!(card.font, TextFont::Rounded);
        assert_eq!(card.background, [4, 5, 6]);
        let settings = &layout.overlays[0].settings;
        assert_eq!((settings.opacity, settings.size), (50, 0.5));
        let adjustments = layout.clips[1].look.adjustments;
        assert_eq!((adjustments.brightness, adjustments.contrast), (10, 20));
    }

    #[test]
    fn a_change_of_something_gone_meanwhile_is_refused() {
        let mut editor = Editor::new().unwrap();
        let playhead = Duration::ZERO;
        let card = TitleCard::default();
        editor
            .apply(Edit::InsertTitleCard { playhead, card })
            .unwrap();
        let clip = editor.layout().clips[0].id;
        let change = json!({"kind": "set_title_card", "clip": clip.number(), "words": "x"});
        let ask = waiting(&mut editor, change);

        editor.apply(Edit::Delete(vec![Item::Clip(clip)])).unwrap();

        assert_eq!(
            ask.edit(&mut editor).map(drop),
            Err(t!("error_gone").into_owned())
        );
    }

    #[test]
    fn loudness_asked_for_keeps_the_fades() {
        let mut editor = Editor::new().unwrap();
        let file = std::env::temp_dir().join(format!("clint-loud-{}.wav", std::process::id()));
        std::fs::write(&file, crate::mcp_rules_tests::second_of_silence()).unwrap();
        let added = editor.apply(Edit::AddSound {
            path: file.clone(),
            at: Duration::ZERO,
        });
        let Ok(Some(item @ Item::Sound(sound))) = added else {
            panic!("no sound was added: {added:?}");
        };
        let levels = editor::Levels {
            fade_in: Duration::from_secs(1),
            ..Default::default()
        };
        editor.apply(Edit::SetLevels { item, levels }).unwrap();

        let change = json!({
            "kind": "set_levels", "item": "sound", "id": sound.number(), "volume": 40,
        });
        let ask = waiting(&mut editor, change);
        accept(&mut editor, &ask);
        std::fs::remove_file(file).unwrap();

        let levels = editor.layout().sounds[0].levels;
        assert_eq!((levels.volume, levels.fade_in.as_secs()), (40, 1));
    }

    #[test]
    fn evening_out_loudness_is_read_and_changed_with_consent() {
        let mut editor = Editor::new().unwrap();
        let file = std::env::temp_dir().join(format!("clint-even-{}.wav", std::process::id()));
        std::fs::write(&file, crate::mcp_rules_tests::second_of_silence()).unwrap();
        let added = editor.apply(Edit::AddSound {
            path: file.clone(),
            at: Duration::ZERO,
        });
        let Ok(Some(Item::Sound(sound))) = added else {
            panic!("no sound was added: {added:?}");
        };
        let even = |editor: &Editor| editor.layout().sounds[0].levels.even;

        let change = json!({
            "kind": "set_levels", "item": "sound", "id": sound.number(), "even_loudness": true,
        });
        let ask = waiting(&mut editor, change);
        assert!(
            ask.consent.ends_with("Even out loudness: on."),
            "{}",
            ask.consent
        );
        assert!(!even(&editor), "changed before consent");
        accept(&mut editor, &ask);
        std::fs::remove_file(file).unwrap();

        assert!(even(&editor));
        let listed = snapshot(&editor.layout(), Duration::ZERO);
        assert_eq!(listed["sounds"][0]["even_loudness"], json!(true));
        assert_eq!(editor.layout().sounds[0].levels.volume, 100);
    }

    #[test]
    fn quieter_during_speech_is_read_and_changed_with_consent_for_sounds_only() {
        let mut editor = Editor::new().unwrap();
        let file = std::env::temp_dir().join(format!("clint-quiet-{}.wav", std::process::id()));
        // A comment must not be silent: a tone in place of the silence.
        let mut wav = crate::mcp_rules_tests::second_of_silence();
        for (index, sample) in wav[44..].chunks_mut(2).enumerate() {
            let level: i16 = if index / 10 % 2 == 0 { 8000 } else { -8000 };
            sample.copy_from_slice(&level.to_le_bytes());
        }
        std::fs::write(&file, wav).unwrap();
        let picture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../editor/tests/reference")
            .join(REFERENCE);
        editor.apply(Edit::AddMedia(picture)).unwrap();
        let added = [
            Edit::AddSound {
                path: file.clone(),
                at: Duration::ZERO,
            },
            Edit::AddComment {
                path: file.clone(),
                at: Duration::ZERO,
            },
        ]
        .map(|edit| match editor.apply(edit) {
            Ok(Some(Item::Sound(sound))) => sound,
            added => panic!("no sound was added: {added:?}"),
        });
        let [music, comment] = added.map(|sound| sound.number());

        let listed = snapshot(&editor.layout(), Duration::ZERO);
        assert_eq!(listed["sounds"][0]["quieter_during_speech"], json!(false));
        assert_eq!(listed["sounds"][1]["comment"], json!(true));
        assert!(listed["sounds"][1]["quieter_during_speech"].is_null());

        let change = json!({
            "kind": "set_levels", "item": "sound", "id": music, "quieter_during_speech": true,
        });
        let ask = waiting(&mut editor, change);
        assert!(
            ask.consent.ends_with("Quieter during speech: on."),
            "{}",
            ask.consent
        );
        assert!(!editor.layout().sounds[0].levels.quieter_during_speech);
        accept(&mut editor, &ask);
        std::fs::remove_file(file).unwrap();
        assert!(editor.layout().sounds[0].levels.quieter_during_speech);
        assert_eq!(editor.layout().sounds[0].levels.volume, 100);

        let clip = editor.layout().clips[0].id.number();
        for (item, id) in [("sound", comment), ("clip", clip)] {
            let change = json!({
                "kind": "set_levels", "item": item, "id": id, "quieter_during_speech": true,
            });
            let request = serde_json::from_value(change).unwrap();
            let said = crate::mcp_change::asked(&request, &mut editor, Duration::ZERO);
            let said = said.map(drop).unwrap_err();
            assert!(
                said.contains("not a comment") || said.contains("video"),
                "{said}"
            );
        }
    }

    #[test]
    fn all_clips_are_evened_by_one_request() {
        let mut editor = Editor::new().unwrap();
        let picture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../editor/tests/reference/borders_black.png");
        editor.apply(Edit::AddMedia(picture)).unwrap();
        let request = json!({"kind": "even_loudness", "even_loudness": true});
        let request = serde_json::from_value(request).unwrap();

        // A photo has no sound: there is nothing to ask the person about.
        let said = crate::mcp_change::asked(&request, &mut editor, Duration::ZERO);

        assert_eq!(said.map(drop), Err(t!("mcp_change_nothing").into_owned()));
    }

    #[test]
    fn noise_reduction_is_read_and_changed_with_consent() {
        let mut editor = Editor::new().unwrap();
        let file = std::env::temp_dir().join(format!("clint-noise-{}.wav", std::process::id()));
        std::fs::write(&file, crate::mcp_rules_tests::second_of_silence()).unwrap();
        let added = editor.apply(Edit::AddSound {
            path: file.clone(),
            at: Duration::ZERO,
        });
        let Ok(Some(Item::Sound(sound))) = added else {
            panic!("no sound was added: {added:?}");
        };
        let read = |editor: &mut Editor| {
            snapshot(&editor.layout(), Duration::ZERO)["sounds"][0]["noise"].clone()
        };
        assert_eq!(read(&mut editor), json!("off"));

        let change = json!({
            "kind": "set_levels", "item": "sound", "id": sound.number(), "noise": "strong",
        });
        let ask = waiting(&mut editor, change);
        // Nothing happens before the person accepts.
        assert_eq!(read(&mut editor), json!("off"));
        accept(&mut editor, &ask);
        std::fs::remove_file(file).unwrap();

        assert_eq!(read(&mut editor), json!("strong"));
        assert_eq!(editor.layout().sounds[0].levels.volume, 100);
    }

    /// What can be asked for is in what is read, and is named to the person.
    #[test]
    fn the_shown_part_of_a_clip_is_read_and_changed_with_consent() {
        let mut editor = Editor::new().unwrap();
        let picture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../editor/tests/reference")
            .join(REFERENCE);
        editor.apply(Edit::AddMedia(picture)).unwrap();
        let clip = editor.layout().clips[0].id;
        let listed = snapshot(&editor.layout(), Duration::ZERO);
        assert_eq!(listed["clips"][0]["part"], json!([0.0, 0.0, 1.0, 1.0]));

        let (edit, consent) = asked_for(
            &mut editor,
            json!({"kind": "set_shown_part", "clip": clip.number(), "part": [0.1, 0.2, 0.5, 0.4]}),
        );

        // Nothing happens before the person accepts.
        assert_eq!(editor.layout().clips[0].shown, ShownPart::WHOLE);
        assert_eq!(
            consent,
            "Change the photo at 0:02.0. Crop: 50 % wide and 40 % high, \
             10 % from the left and 20 % from the top."
        );
        editor.apply(edit).unwrap();
        let listed = snapshot(&editor.layout(), Duration::ZERO);
        assert_eq!(listed["clips"][0]["part"], json!([0.1, 0.2, 0.5, 0.4]));

        let back = json!({"kind": "set_shown_part", "clip": clip.number()});
        let (edit, consent) = asked_for(&mut editor, back);
        assert_eq!(
            consent,
            "Change the photo at 0:02.0. Crop: the whole picture."
        );
        editor.apply(edit).unwrap();
        assert_eq!(editor.layout().clips[0].shown, ShownPart::WHOLE);
    }

    #[test]
    fn the_movement_of_a_photo_is_read_and_changed_with_consent() {
        let mut editor = Editor::new().unwrap();
        let picture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../editor/tests/reference")
            .join(REFERENCE);
        editor.apply(Edit::AddMedia(picture)).unwrap();
        let clip = editor.layout().clips[0].id;
        let movement = |editor: &Editor| {
            snapshot(&editor.layout(), Duration::ZERO)["clips"][0]["movement"].clone()
        };
        assert_eq!(movement(&editor), "none");

        for name in ["zoom_in", "zoom_out", "left", "right", "none"] {
            let before = movement(&editor);
            let (edit, consent) = asked_for(
                &mut editor,
                json!({"kind": "set_movement", "clip": clip.number(), "movement": name}),
            );
            // Nothing happens before the person accepts.
            assert_eq!(movement(&editor), before);
            let said = match name {
                "zoom_in" => "Zoom in",
                "zoom_out" => "Zoom out",
                "left" => "To the left",
                "right" => "To the right",
                _ => "None",
            };
            assert_eq!(
                consent,
                format!("Change the photo at 0:02.0. Movement: {said}.")
            );
            editor.apply(edit).unwrap();
            assert_eq!(movement(&editor), name);
        }
    }

    /// What an agent's bridge says over the socket: a greeting, then these changes, one
    /// right after the other.
    #[cfg(unix)]
    fn agent(socket: &Path, changes: &[serde_json::Value]) -> std::os::unix::net::UnixStream {
        use std::io::Write as _;
        let greeting = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"},
        }});
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        let mut said = format!("{greeting}\n{ready}\n");
        for (i, change) in changes.iter().enumerate() {
            let call = json!({"jsonrpc": "2.0", "id": i + 1, "method": "tools/call",
                "params": {"name": "change_film", "arguments": change}});
            said.push_str(&format!("{call}\n"));
        }
        let mut stream = std::os::unix::net::UnixStream::connect(socket).unwrap();
        stream.write_all(said.as_bytes()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        stream
    }

    #[cfg(unix)]
    #[test]
    fn requests_are_asked_in_order_and_all_answered_when_the_window_stops_listening() {
        use std::io::{BufRead as _, BufReader};
        const MANY: usize = 30;
        let mut editor = Editor::new().unwrap();
        let playhead = Duration::ZERO;
        let card = TitleCard::default();
        editor
            .apply(Edit::InsertTitleCard { playhead, card })
            .unwrap();
        let clip = editor.layout().clips[0].id.number();
        let editor = Some(Arc::new(Mutex::new(editor)));
        let folder = std::env::temp_dir().join(format!("clint-mcp-{}", std::process::id()));
        let socket = folder.join("mcp.sock");
        let (server, asks) =
            WindowMcp::listen_at(Some(socket.clone()), editor, Default::default()).unwrap();
        let changes: Vec<_> = (0..MANY)
            .map(|i| json!({"kind": "set_title_card", "clip": clip, "words": i.to_string()}))
            .collect();
        let stream = agent(&socket, &changes);

        let waiting: Vec<Ask> = (0..MANY)
            .map(|_| asks.recv_timeout(Duration::from_secs(20)).unwrap())
            .collect();
        let order: Vec<_> = (waiting.iter())
            .map(|ask| ask.request.words.clone().unwrap())
            .collect();
        let sent: Vec<_> = (0..MANY).map(|i| i.to_string()).collect();
        assert_eq!(order, sent);

        // Half are answered as the window does it, the others it never gets to.
        let mut waiting = waiting.into_iter();
        for ask in waiting.by_ref().take(MANY / 2) {
            let _ = ask.reply.send(Verdict::Refused);
        }
        let rest: Vec<Ask> = waiting.collect();
        drop(server);
        drop(rest);

        let refused = t!("mcp_change_refused");
        let answers = BufReader::new(stream)
            .lines()
            .map_while(Result::ok)
            .filter(|line| line.contains(refused.as_ref()))
            .count();
        assert_eq!(answers, MANY);
    }

    const REFERENCE: &str = "borders_black.png";

    #[cfg(unix)]
    #[test]
    fn a_text_of_a_comment_is_said_to_go_with_it() {
        let dir = std::env::temp_dir().join(format!("clint-mcp-comment-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("ggml-base.bin");
        std::fs::write(&model, b"stand-in model").unwrap();
        // Two seconds of a tone that comes and goes like syllables.
        let samples: Vec<u8> = (0..32_000)
            .flat_map(|at| {
                let time = f64::from(at) / 16_000.0;
                let loud = 0.55 + 0.45 * (time * 25.0).sin();
                let value = (time * 3000.0).sin() * loud * 16_000.0;
                (value as i16).to_le_bytes()
            })
            .collect();
        let bytes = samples.len() as u32;
        let mut wav = b"RIFF".to_vec();
        for field in [
            &(bytes + 36).to_le_bytes()[..],
            b"WAVEfmt ",
            &16_u32.to_le_bytes(),
            &[1, 0, 1, 0],
            &16_000_u32.to_le_bytes(),
            &32_000_u32.to_le_bytes(),
            &[2, 0, 16, 0],
            b"data",
            &bytes.to_le_bytes(),
            &samples,
        ] {
            wav.extend_from_slice(field);
        }
        let spoken = dir.join("spoken.wav");
        std::fs::write(&spoken, wav).unwrap();
        let mut editor = Editor::new().unwrap();
        let card = TitleCard::default();
        let playhead = Duration::ZERO;
        editor
            .apply(Edit::InsertTitleCard { playhead, card })
            .unwrap();
        let stand_in = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../editor/tests/media/whisper-stretches.sh"
        );
        editor.use_whisper(stand_in);
        editor.use_whisper_model(model);
        let edit = Edit::AddComment {
            path: spoken,
            at: playhead,
        };
        let Some(Item::Sound(sound)) = editor.apply(edit).unwrap() else {
            panic!("no comment was added");
        };
        editor.apply(Edit::RecogniseComment { sound }).unwrap();
        let typed = editor::Text {
            words: "Typed".into(),
            ..Default::default()
        };
        editor
            .apply(Edit::AddText {
                at: playhead,
                text: typed,
            })
            .unwrap();

        let listed = snapshot(&editor.layout(), playhead);

        let with: Vec<(&str, bool)> = (listed["texts"].as_array().unwrap().iter())
            .map(|text| {
                let words = text["words"].as_str().unwrap();
                (words, text["with_comment"].as_bool().unwrap())
            })
            .collect();
        assert!(with.contains(&("Typed", false)), "{with:?}");
        assert!(
            with.iter().filter(|(_, with)| *with).count() >= 1,
            "{with:?}"
        );
        assert!(read_project_description().contains("with_comment"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn styles_and_colours_of_texts_and_title_cards_are_listed() {
        let mut editor = Editor::new().unwrap();
        let card = TitleCard {
            background: [7, 8, 9],
            ..TitleCard::default()
        };
        let playhead = Duration::ZERO;
        editor
            .apply(Edit::InsertTitleCard { playhead, card })
            .unwrap();
        let mut text = editor::Text {
            words: "Hello".into(),
            ..Default::default()
        };
        text.colours.text = Some([1, 2, 3]);
        text.colours.background = Some(editor::Background::Without);
        editor.apply(Edit::AddText { at: playhead, text }).unwrap();

        let listed = snapshot(&editor.layout(), playhead);

        let shown = &listed["texts"][0];
        assert_eq!(shown["style"], "plain");
        assert_eq!(shown["text_colour"], json!([1, 2, 3]));
        assert_eq!(shown["text_background"], "none");
        let card = &listed["clips"][0];
        assert_eq!(card["style"], "plain");
        assert_eq!(card["background"], json!([7, 8, 9]));
        assert!(card["text_colour"].is_null());
        assert!(card["text_background"].is_null());
        assert_eq!(shown["font"], "neutral");
        assert_eq!(card["font"], "neutral");
    }

    #[test]
    fn what_decides_how_the_picture_looks_is_listed() {
        let mut editor = Editor::new().unwrap();
        let file = std::env::temp_dir().join(format!("clint-listed-{}.ppm", std::process::id()));
        let mut picture = b"P6 40 30 255 ".to_vec();
        picture.extend([128; 40 * 30 * 3]);
        std::fs::write(&file, picture).unwrap();
        editor.apply(Edit::AddMedia(file.clone())).unwrap();
        let text = editor::Text {
            words: "Hello".into(),
            position: Some([0.25, 0.75]),
            scale: 2.0,
            opacity: 60,
            fade_in: Duration::from_millis(100),
            fade_out: Duration::from_millis(200),
            ..Default::default()
        };
        let at = Duration::ZERO;
        editor.apply(Edit::AddText { at, text }).unwrap();

        let listed = snapshot(&editor.layout(), at);
        std::fs::remove_file(file).unwrap();

        assert_eq!(listed["aspect_ratio"], "standard");
        assert_eq!(listed["clips"][0]["picture_size"], json!([40, 30]));
        assert_eq!(listed["clips"][0]["borders"], "blur");
        let text = &listed["texts"][0];
        assert_eq!(text["position_x"], 0.25);
        assert_eq!(text["position_y"], 0.75);
        assert_eq!(text["scale"], 2.0);
        assert_eq!(text["opacity"], 60);
        assert_eq!(text["fade_in_ms"], 100);
        assert_eq!(text["fade_out_ms"], 200);
    }

    #[test]
    fn volume_and_fades_are_listed_as_they_are_set() {
        let mut editor = Editor::new().unwrap();
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let video = here.join("../editor/tests/media/hevc.mp4");
        let picture = here.join("../editor/tests/reference").join(REFERENCE);
        let sound = std::env::temp_dir().join(format!("clint-listed-{}.wav", std::process::id()));
        std::fs::write(&sound, crate::mcp_rules_tests::second_of_silence()).unwrap();
        let at = Duration::ZERO;
        editor.apply(Edit::AddMedia(video.clone())).unwrap();
        for path in [video, picture] {
            editor.apply(Edit::AddOverlay { path, at }).unwrap();
        }
        let path = sound.clone();
        editor.apply(Edit::AddSound { path, at }).unwrap();
        let read = |editor: &Editor| snapshot(&editor.layout(), Duration::ZERO);
        let levels = |listed: &serde_json::Value| {
            json!([
                listed["volume"],
                listed["fade_in_ms"],
                listed["fade_out_ms"]
            ])
        };

        let listed = read(&editor);
        assert_eq!(levels(&listed["clips"][0]), json!([100, 0, 0]));
        assert_eq!(levels(&listed["sounds"][0]), json!([100, 0, 0]));
        assert_eq!(levels(&listed["overlays"][0]), json!([100, 0, 0]));
        // A photo is silent, and fades only as a picture.
        assert_eq!(levels(&listed["overlays"][1]), json!([null, 0, 0]));

        let layout = editor.layout();
        let (clip, music) = (layout.clips[0].id, layout.sounds[0].id);
        let overlay = layout.overlays[0].id.number();
        // Fades of a clip or sound are only set in the window.
        let faded = editor::Levels {
            fade_in: Duration::from_millis(200),
            fade_out: Duration::from_millis(300),
            ..Default::default()
        };
        for item in [Item::Clip(clip), Item::Sound(music)] {
            let levels = faded;
            editor.apply(Edit::SetLevels { item, levels }).unwrap();
        }
        for change in [
            json!({"kind": "set_levels", "item": "clip", "id": clip.number(), "volume": 40}),
            // Muted.
            json!({"kind": "set_levels", "item": "sound", "id": music.number(), "volume": 0}),
            json!({"kind": "set_overlay", "overlay": overlay, "volume": 60,
                "fade_in_ms": 100, "fade_out_ms": 150}),
        ] {
            let ask = waiting(&mut editor, change);
            accept(&mut editor, &ask);
        }

        let listed = read(&editor);
        std::fs::remove_file(sound).unwrap();
        assert_eq!(levels(&listed["clips"][0]), json!([40, 200, 300]));
        assert_eq!(levels(&listed["sounds"][0]), json!([0, 200, 300]));
        assert_eq!(levels(&listed["overlays"][0]), json!([60, 100, 150]));
    }

    #[test]
    fn overlays_and_transitions_are_listed() {
        let mut editor = Editor::new().unwrap();
        for at in [0, 3000] {
            let edit = Edit::InsertTitleCard {
                playhead: Duration::from_millis(at),
                card: TitleCard::default(),
            };
            editor.apply(edit).unwrap();
        }
        let first = editor.layout().clips[0].id;
        let transition = Some(Transition {
            kind: TransitionKind::ThroughBlack,
            length: Duration::from_millis(1000),
        });
        let edit = Edit::SetTransition {
            clip: first,
            transition,
        };
        editor.apply(edit).unwrap();
        let picture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../editor/tests/reference")
            .join(REFERENCE);
        let added = editor.apply(Edit::AddOverlay {
            path: picture,
            at: Duration::from_millis(500),
        });
        let Ok(Some(Item::Overlay(overlay))) = added else {
            panic!("no overlay was added: {added:?}");
        };

        let listed = snapshot(&editor.layout(), Duration::ZERO);

        let shown = &listed["overlays"][0];
        assert_eq!(shown["id"], overlay.number());
        assert_eq!(shown["clip"], first.number());
        assert_eq!(shown["start_ms"], 500);
        assert!(shown["source"].as_str().unwrap().ends_with(REFERENCE));
        assert!(shown["length_ms"].as_u64().unwrap() > 0);
        // A transition goes by the number of the clip it is behind.
        let change = json!([{
            "id": first.number(),
            "kind": "through_black",
            "start_ms": 2000,
            "length_ms": 1000,
        }]);
        assert_eq!(listed["transitions"], change);
    }
}
