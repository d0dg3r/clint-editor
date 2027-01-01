//! The window's content and its view state: what is selected and where the playhead is.
//! The film itself is only read and changed through the editor: quick changes by way of
//! `edit`, everything that reads files as an `Action`, off the interface thread.

mod about;
mod close;
mod colours;
pub(crate) use colours::colour_said;
mod crash;
mod crop;
mod edit_menu;
mod fonts;
mod framing;
mod handles;
pub mod keys;
mod levels;
mod look;
mod media;
mod movement;
mod overlay;
mod panel;
mod pin;
mod preview;
mod project;
mod recognise;
mod report;
mod screen;
mod selection;
mod speed;
mod start;
mod strip;
mod text;
mod title_card;
mod transition;
mod updates;

use crate::command_line::{self, is_project};
use crate::export::{self, ExportBar};
use crate::export_dialog::{self, ExportDialog};
use crate::mcp::{Ask, Verdict, WindowMcp};
use crate::measure::{Measure, Next};
use crate::recording::{MicError, Recording};
use crate::sound::Output;
use crate::speech::SpeechBar;
use crate::transport::Transport;
use crate::{messages, theme};
use editor::{
    ClipId, Edit, Editor, ExportJob, Item, LastRun, Layout, PREVIEW_RATE, ProjectError,
    RecentProject, SaveState, SaveStatus, SpeechSource,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::Selectable as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use keys::{
    CopySelected, CutSelected, DeleteSelected, Deselect, Duplicate, NextFrame, NextSecond,
    PasteCopied, PreviousFrame, PreviousSecond, Redo, SelectAllClips, Split, ToEnd, ToStart,
    TogglePlay, Undo, ZoomFit, ZoomIn, ZoomOut,
};
use project::ProjectInfo;
pub use project::data_folder;
use rust_i18n::t;
pub use screen::{Places, Screen};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::oneshot;

/// The space around the window's content.
const MARGIN: Pixels = px(12.);
/// A narrower window has no room for words beside playback.
const NARROW: Pixels = px(700.);
/// A narrower window has no room for words on every button that adds something.
/// The default window has it, also in German.
const ADD_ROOM: Pixels = px(1100.);

pub struct MainView {
    /// How the measuring of loudness goes, whether the window waits for it, and how many
    /// measurements the film it plays knows of.
    measuring: Option<editor::Measuring>,
    waiting_for_loudness: bool,
    loudness_known: u64,
    /// The MCP server of this window, while the person has turned MCP on. Dropped before
    /// the editor, so that a reader never outlives the project lock.
    mcp: Option<WindowMcp>,
    /// The receiver of the MCP server that is on now, so a stopped server cannot drop a later ask.
    agent_asks: Option<Arc<Mutex<Receiver<Ask>>>>,
    /// The change the window is asking about now.
    agent_ask: Option<Ask>,
    /// Further changes, shown one after the other.
    agent_waiting: VecDeque<Ask>,
    /// Shared with the background tasks that decode. `None` without usable graphics.
    editor: Option<Arc<Mutex<Editor>>>,
    /// What the editor says about the film, as of the last change.
    layout: Layout,
    can_undo: bool,
    can_redo: bool,
    selection: selection::Selection,
    playhead: Duration,
    /// The playhead in milliseconds, for MCP to read while the window holds the film.
    shared_playhead: Arc<AtomicU64>,
    preview: preview::Preview,
    places: Places,
    /// Plays the film and composes the preview. It reads its own snapshot of the film, so
    /// it never waits for the editor. `None` without usable graphics.
    transport: Option<Transport>,
    measure: Option<Measure>,
    /// Why the film is silent.
    sound_problem: Option<String>,
    /// The spoken comment being recorded, if any.
    recording: Option<Recording>,
    strip: strip::Strip,
    look: look::LookPanel,
    title_card: title_card::TitleCardControls,
    colours: colours::ColourControls,
    fonts: fonts::FontControls,
    texts: text::TextControls,
    overlays: overlay::OverlayControls,
    handles: handles::Handles,
    crop: crop::Crop,
    length_slider: media::LengthSlider,
    level_sliders: levels::LevelSliders,
    transition_slider: transition::TransitionSlider,
    message: Option<String>,
    /// What was deleted last, said while undo is offered for it.
    deleted: Option<String>,
    /// An action is being carried out.
    busy: bool,
    /// A step begun by `adjust` is open.
    adjusting: bool,
    /// While a paste is under way: how often it was asked for again meanwhile.
    pasting: Option<usize>,
    /// The export that runs or has just ended.
    export: Option<Entity<ExportBar>>,
    /// The speech that is being listened to.
    speech: Option<Entity<SpeechBar>>,
    /// The agent that waits for that.
    speech_reply: Option<oneshot::Sender<Verdict>>,
    /// Which videos have a sound, as far as it was asked.
    with_sound: HashMap<PathBuf, bool>,
    project: ProjectInfo,
    /// The projects to go back to.
    recent: Vec<RecentProject>,
    /// The draft of which the start screen asks whether to delete it.
    draft_to_delete: Option<PathBuf>,
    save: Option<SaveStatus>,
    /// How the app ended the last time, until the user is told.
    last_run: LastRun,
    ask_for_missing: bool,
    updates: updates::NewVersions,
    focus: FocusHandle,
    _appearance: Subscription,
    _quit: Subscription,
}

/// Something the user wants done that reads files, and so takes a while.
enum Action {
    /// Puts videos and photos behind the clip at the playhead, one after the other.
    AddFiles {
        paths: Vec<PathBuf>,
        playhead: Duration,
    },
    /// Lays videos and images over the film, from the film time `at` on.
    AddOverlays {
        paths: Vec<PathBuf>,
        at: Duration,
    },
    /// Lays the sound of files over the film, from the film time `at` on.
    AddSounds {
        paths: Vec<PathBuf>,
        at: Duration,
    },
    /// Places a recorded comment as a sound pinned at the playhead.
    AddComment {
        path: PathBuf,
        at: Duration,
    },

    /// Continues where the user left off, or with the project the app was started with.
    Resume {
        data_folder: PathBuf,
        /// Begins with a new draft instead.
        anew: bool,
        project: Option<PathBuf>,
    },
    Open(PathBuf),
    NewProject,
    DeleteDraft(PathBuf),
    /// Fills an empty project with what it held before.
    BringBack,
    /// Pastes what was copied at the film time `at`.
    Paste {
        at: Duration,
    },
    /// An accepted change of an agent that reads files, and where to say how it went.
    AgentCopy {
        edit: Edit,
        reply: oneshot::Sender<Verdict>,
    },
    SaveAs(PathBuf),
    Export {
        target: PathBuf,
        chosen: export_dialog::Chosen,
    },
    Relocate {
        from: PathBuf,
        to: PathBuf,
    },
}

impl Action {
    /// What to do with files the user chose or dropped: a project is opened, everything else
    /// goes into the film.
    fn for_files(mut paths: Vec<PathBuf>, playhead: Duration) -> Action {
        match paths.iter().position(|path| is_project(path)) {
            Some(project) => Action::Open(paths.swap_remove(project)),
            None => Action::AddFiles { paths, playhead },
        }
    }
}

/// What an action leaves for the window to do.
#[derive(Default)]
struct Outcome {
    message: Option<String>,
    /// An export that is ready to run, and its target.
    export: Option<(ExportJob, PathBuf)>,
    added: Option<Item>,
    /// The clips there were before a paste, so that the new ones are selected.
    clips_before: Option<HashSet<ClipId>>,
    /// Another project is open now.
    switched: bool,
    /// Files may be readable that were not before.
    found: bool,
    /// The projects to go back to, if that may be others now.
    recent: Option<Vec<RecentProject>>,
}

/// A button that stands out while it is the chosen one.
pub(crate) fn chooser(id: impl Into<ElementId>, chosen: bool) -> Button {
    let button = Button::new(id).selected(chosen);
    if chosen { button.primary() } else { button }
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let measure = Measure::from_arguments();
        // Before the graphics card is used, which can crash the app.
        let last_run = match project::data_folder().filter(|_| measure.is_none()) {
            Some(data_folder) => editor::begin_run(&data_folder),
            None => LastRun::Ended,
        };
        let (editor, message) = match Editor::new() {
            Ok(editor) => (Some(editor), None),
            Err(error) => (None, Some(messages::render(&error))),
        };
        let strip = strip::Strip::new(
            editor.as_ref().map(Editor::thumbnails),
            editor.as_ref().map(Editor::waveforms),
        );
        let look = look::LookPanel::new(editor.as_ref().map(Editor::thumbnails), window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let save = editor.as_ref().map(Editor::save_status);
        let measuring = editor.as_ref().map(Editor::loudness);
        let mut sound_problem = None;
        let transport = editor.as_ref().map(|editor| {
            let (transport, silent_because) = Transport::new(editor.film());
            if let Some(reason) = silent_because {
                editor::fault("sound output", reason);
                sound_problem = Some(t!("error_no_sound").into_owned());
            }
            transport
        });
        let editor = editor.map(|editor| Arc::new(Mutex::new(editor)));
        if let Some(editor) = editor.clone() {
            // The last change must be on disk before the app ends.
            window.on_window_should_close(cx, move |window, cx| {
                let saved = lock(&editor).finish_saving().is_ok();
                if !saved {
                    close::ask(window, cx);
                }
                saved
            });
        }
        let mut this = Self {
            measuring,
            waiting_for_loudness: false,
            loudness_known: 0,
            mcp: None,
            agent_asks: None,
            agent_ask: None,
            agent_waiting: VecDeque::new(),
            editor,
            layout: Layout::default(),
            can_undo: false,
            can_redo: false,
            selection: selection::Selection::default(),
            playhead: Duration::ZERO,
            shared_playhead: Arc::new(AtomicU64::new(0)),
            preview: preview::Preview::default(),
            places: Places::default(),
            transport,
            measure,
            sound_problem,
            recording: None,
            strip,
            look,
            title_card: title_card::TitleCardControls::new(window, cx),
            colours: colours::ColourControls::new(window, cx),
            fonts: Default::default(),
            texts: text::TextControls::new(window, cx),
            overlays: overlay::OverlayControls::new(window, cx),
            handles: handles::Handles::default(),
            crop: crop::Crop::default(),
            length_slider: media::LengthSlider::new(window, cx),
            level_sliders: levels::LevelSliders::new(window, cx),
            transition_slider: transition::TransitionSlider::new(window, cx),
            message,
            deleted: None,
            busy: false,
            adjusting: false,
            pasting: None,
            export: None,
            speech: None,
            speech_reply: None,
            with_sound: HashMap::new(),
            project: ProjectInfo::default(),
            recent: Vec::new(),
            draft_to_delete: None,
            save,
            last_run,
            ask_for_missing: true,
            updates: updates::NewVersions::default(),
            focus,
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                theme::follow_system(window, cx)
            }),
            // Stop the player's threads before the program ends.
            _quit: cx.on_app_quit(|this, _| {
                this.drop_agent_asks();
                this.agent_asks = None;
                this.mcp = None;
                this.transport = None;
                async {}
            }),
        };
        if let Some(measure) = &this.measure {
            // Measuring neither opens nor saves the user's project.
            let paths = measure.videos.clone();
            let playhead = Duration::ZERO;
            this.perform(
                async move { Ok(Some(Action::AddFiles { paths, playhead })) },
                window,
                cx,
            );
            return this;
        }
        match project::data_folder() {
            Some(data_folder) => {
                let resume = Action::Resume {
                    data_folder,
                    anew: last_run == LastRun::KeptCrashing,
                    project: command_line::project(),
                };
                this.perform(async move { Ok(Some(resume)) }, window, cx);
                crash::settle_later(cx);
                this.updates = updates::NewVersions::new();
                this.look_for_new_version(cx);
            }
            None => this.message = Some(t!("error_data_folder").into_owned()),
        }
        this
    }

    /// Applies an edit that belongs to the step under way, which `end_adjusting` ends: typing
    /// in a field, moving a slider, or dragging in a lane or on the preview.
    pub(super) fn adjust(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let result = {
            let mut editor = lock(&editor);
            editor.begin_step();
            editor.apply(edit)
        };
        self.adjusting = true;
        self.message = result.err().map(|error| messages::edit(&error));
        self.film_changed(window, cx);
        // What is being changed should be seen.
        if self.strip.holds_in_lane() {
            // Only in the preview: the playhead stays, to be snapped to.
            self.preview_held();
        } else {
            self.show_selected_text(window, cx);
            self.show_selected_overlay(window, cx);
        }
        if let Some((clip, _)) = self.selected_card() {
            // Where its words have appeared completely.
            let shown = clip.start + clip.words_appeared();
            if self.playhead < shown || self.playhead >= clip.start + clip.length {
                self.set_playhead(shown, window, cx);
            }
        }
    }

    /// Shows the text or overlay held in its lane, where the playhead is not on it.
    fn preview_held(&mut self) {
        let text = self
            .selected_text()
            .map(|text| (text.start + text.appeared()..text.end(), Duration::ZERO));
        let overlay = self.selected_overlay().map(|overlay| {
            let fade = overlay.settings.fade_in;
            let half = overlay.settings.length / 2;
            (overlay.start..overlay.end(), fade.min(half))
        });
        if let Some((shown, appeared)) = text.or(overlay)
            && !shown.contains(&self.playhead)
            && !self.is_playing()
            && let Some(transport) = &mut self.transport
        {
            transport.player.show(shown.start + appeared);
        }
    }

    /// Turns MCP on or off. A fresh start leaves it off. Reading does not change the film.
    /// A change waits until the person accepts it.
    fn toggle_mcp(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp.is_some() {
            // Answer waiting changes before the server thread is joined.
            self.drop_agent_asks();
            self.agent_asks = None;
            self.mcp = None;
        } else {
            match WindowMcp::start(self.editor.clone(), Arc::clone(&self.shared_playhead)) {
                Ok((server, asked)) => {
                    self.mcp = Some(server);
                    let asked = Arc::new(Mutex::new(asked));
                    self.agent_asks = Some(asked.clone());
                    self.watch_agent(asked, window, cx);
                }
                Err(error) => self.message = Some(error),
            }
        }
        cx.notify();
    }

    /// Brings each change the agent asks for into the window.
    fn watch_agent(
        &self,
        asked: Arc<Mutex<Receiver<Ask>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let waiting = asked.clone();
                let received = cx
                    .background_executor()
                    .spawn(async move { lock(&waiting).recv() })
                    .await;
                match received {
                    Ok(ask) => {
                        if this
                            .update_in(cx, |this, window, cx| this.take_agent_ask(ask, window, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(_) => {
                        let asked = asked.clone();
                        let _ = this.update(cx, |this, cx| {
                            if this
                                .agent_asks
                                .as_ref()
                                .is_some_and(|current| Arc::ptr_eq(current, &asked))
                            {
                                this.drop_agent_asks();
                                this.agent_asks = None;
                                cx.notify();
                            }
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn take_agent_ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        if self.mcp.is_none() {
            let _ = ask.reply.send(Verdict::Refused);
            return;
        }
        if self.agent_ask.is_some() {
            self.agent_waiting.push_back(ask);
        } else {
            self.show_agent_ask(ask, window, cx);
        }
    }

    fn show_next_agent_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent_ask.is_none()
            && let Some(ask) = self.agent_waiting.pop_front()
        {
            self.show_agent_ask(ask, window, cx);
        }
    }

    /// Shows the change and pauses, so the person can read it and answer.
    fn show_agent_ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_ask = Some(ask);
        if self.is_playing() {
            self.set_playhead(self.playhead, window, cx);
        }
        // During playback the interface is kept as it was drawn.
        cx.notify();
    }

    /// Drops every unanswered change. The agent is refused and the film stays as it was.
    fn drop_agent_asks(&mut self) {
        if let Some(ask) = self.agent_ask.take() {
            let _ = ask.reply.send(Verdict::Refused);
        }
        for ask in self.agent_waiting.drain(..) {
            let _ = ask.reply.send(Verdict::Refused);
        }
    }

    /// Applies the change the person accepted, the same way a hand edit does.
    fn accept_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(ask) = self.agent_ask.take() else {
            return;
        };
        let Some(editor) = self.editor.clone() else {
            let failed = Verdict::Failed(t!("error_graphics").into_owned());
            let _ = ask.reply.send(failed);
            return;
        };
        // From the film as it is now: it may have changed since the question.
        let edit = match ask.edit(&mut lock(&editor)) {
            Ok(edit) => edit,
            Err(said) => {
                self.message = Some(said.clone());
                let _ = ask.reply.send(Verdict::Failed(said));
                self.show_next_agent_ask(window, cx);
                cx.notify();
                return;
            }
        };
        // Listening takes long, so it has a bar of its own and answers when that ends.
        let speech = match edit {
            Edit::RecogniseComment { sound } => Some(SpeechSource::Comment(sound)),
            Edit::RecogniseClip { clip } => Some(SpeechSource::Clip(clip)),
            _ => None,
        };
        if let Some(of) = speech {
            self.start_speech(of, Some(ask.reply), window, cx);
            self.show_next_agent_ask(window, cx);
            return;
        }
        // Copying may copy a recording and open a video, so it is an action.
        if matches!(edit, Edit::CopyTo { .. }) {
            let reply = ask.reply;
            self.perform(
                async move { Ok(Some(Action::AgentCopy { edit, reply })) },
                window,
                cx,
            );
            self.show_next_agent_ask(window, cx);
            return;
        }
        let verdict = match self.edit(window, cx, {
            let edit = edit.clone();
            move |editor| editor.apply(edit)
        }) {
            Some(Ok(_)) => Verdict::Accepted,
            Some(Err(error)) => {
                let said = messages::edit(&error);
                self.message = Some(said.clone());
                Verdict::Failed(said)
            }
            None => Verdict::Failed(t!("error_graphics").into_owned()),
        };
        let _ = ask.reply.send(verdict);
        self.show_next_agent_ask(window, cx);
        cx.notify();
    }

    /// Leaves the film as it was.
    fn refuse_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ask) = self.agent_ask.take() {
            let _ = ask.reply.send(Verdict::Refused);
        }
        self.show_next_agent_ask(window, cx);
        cx.notify();
    }

    /// Ends the step that `adjust` began, if one is open.
    pub(super) fn end_adjusting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.adjusting)
            && let Some(editor) = self.editor.clone()
        {
            lock(&editor).end_step();
            self.film_changed(window, cx);
        }
    }

    /// Runs a quick `change` on the editor and brings the window up to date with the film.
    /// Nothing happens while an action is being carried out.
    fn edit<T>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Editor) -> T,
    ) -> Option<T> {
        if self.busy {
            return None;
        }
        // Another change does not belong to the step under way.
        self.end_adjusting(window, cx);
        self.end_trim(window, cx);
        let editor = self.editor.clone()?;
        let result = change(&mut lock(&editor));
        self.message = None;
        self.film_changed(window, cx);
        Some(result)
    }

    /// Reads the film anew after it may have changed.
    fn film_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let (project, film) = {
            let editor = lock(&editor);
            self.layout = editor.layout();
            self.can_undo = editor.can_undo();
            self.can_redo = editor.can_redo();
            let project = ProjectInfo {
                name: editor.project_name(),
                missing: editor.missing(),
                can_bring_back: editor.can_bring_back(),
            };
            (project, self.crop.preview(editor.film()))
        };
        self.show_project(project, window);
        // Whatever changed, undo would now take back something else.
        self.deleted = None;
        self.strip
            .hold_thumbnails(self.look.dragging || self.crop.holds());
        self.watch_saving(cx);
        self.watch_loudness(cx);
        self.leave_gone_items();
        // A drag of clips ends with them.
        let gone = |clips: Vec<ClipId>| clips.iter().any(|&id| self.layout.clip(id).is_none());
        if self.strip.dragged_clips(cx).is_some_and(gone) {
            cx.stop_active_drag(window);
            self.strip.leave_clips();
        }
        let Some(transport) = &mut self.transport else {
            return;
        };
        let was_playing = transport.player.is_playing();
        // Saving, for one, changes nothing to see, and playback goes on.
        if transport.set_film(film) {
            transport.dragging = None;
            // The change paused: the playhead is where the player stopped.
            if was_playing {
                self.playhead = transport.player.position();
            }
            self.set_playhead(self.playhead, window, cx);
        }
        cx.notify();
    }

    /// Notes where the playhead is, so that MCP reads the same place as the window.
    fn remember_playhead(&self) {
        let millis = u64::try_from(self.playhead.as_millis()).unwrap_or(u64::MAX);
        self.shared_playhead.store(millis, Ordering::SeqCst);
    }

    /// Whether a spoken comment is being recorded: the film stays quiet and the playhead still.
    fn recording_holds(&self) -> bool {
        self.recording.is_some()
    }

    /// Moves the playhead and shows the picture there.
    fn set_playhead(&mut self, time: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let time = time.min(self.layout.length);
        if self.recording_holds() && time != self.playhead {
            return;
        }
        self.playhead = time;
        self.remember_playhead();
        if let Some(transport) = &mut self.transport {
            transport.stop_at = None;
        }
        if self.layout.clips.is_empty() {
            self.preview.error = None;
            self.preview.show(None, window);
        } else if let Some(transport) = &mut self.transport {
            transport.player.show(self.playhead);
        }
        cx.notify();
    }

    /// Moves the playhead while the mouse is held on the ruler: playback waits and only key
    /// pictures are shown, which are quick to reach.
    fn scrub_to(&mut self, time: Duration, cx: &mut Context<Self>) {
        if self.recording_holds() {
            return;
        }
        let Some(transport) = &mut self.transport else {
            return;
        };
        if self.layout.clips.is_empty() {
            return;
        }
        let playing = transport.player.is_playing();
        transport.stop_at = None;
        transport.dragging.get_or_insert(playing);
        self.playhead = time.min(self.layout.length);
        transport.player.scrub(self.playhead);
        self.remember_playhead();
        cx.notify();
    }

    /// Shows the exact picture where the drag or click ended, and plays on if the film was
    /// playing.
    fn end_scrub(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        // A slider whose panel disappeared under the mouse never reports its release.
        self.end_look_step(cx);
        let recording = self.recording.is_some();
        let Some(transport) = &mut self.transport else {
            return;
        };
        let Some(was_playing) = transport.dragging.take() else {
            return;
        };
        transport.player.seek(self.playhead);
        if was_playing && !recording {
            transport.player.resume();
        }
        cx.notify();
    }

    pub fn toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording_holds() {
            return;
        }
        // Nothing old may lie over the film while it plays.
        if !self.busy {
            self.message = None;
        }
        self.deleted = None;
        // The film is played, not the picture a part is chosen from.
        self.end_cropping(window, cx);
        if let Some(transport) = &mut self.transport
            && transport.dragging.is_none()
        {
            transport.stop_at = None;
            if transport.player.is_playing() {
                transport.player.pause();
                self.playhead = transport.player.position();
            } else {
                transport.player.play();
            }
            self.remember_playhead();
            cx.notify();
        }
    }

    fn is_playing(&self) -> bool {
        self.transport
            .as_ref()
            .is_some_and(|transport| transport.player.is_playing())
    }

    /// Whether the player has to be asked for pictures without anything else happening.
    fn expects_pictures(&self) -> bool {
        let transport = self.transport.as_ref();
        // Once more after the end, to take over that playback has stopped.
        transport.is_some_and(|transport| transport.player.is_busy() || transport.was_playing)
            || self.measure.is_some()
    }

    /// Takes over what the player has to show since the last frame of the window. Returns
    /// whether the window has to be drawn anew. The interface itself is only told to if
    /// more has changed than the picture and the playhead, see `screen.rs`.
    fn follow_player(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(transport) = &mut self.transport else {
            return false;
        };
        if transport.output.is_lost() {
            // The device was unplugged: go on with the new default one.
            let (output, _) = Output::open(transport.player.sound_feed());
            transport.output = output;
        }
        if let Some(error) = transport.player.take_sound_error() {
            self.message = Some(messages::sound(&error));
            cx.notify();
        }
        // A transition is shown, not the whole film behind it.
        if let Some(stop) = transport.stop_at
            && transport.player.position() >= stop
        {
            transport.stop_at = None;
            transport.player.pause();
        }
        // The playhead goes with the film, also over its last step to the end.
        let recording = self.recording.is_some();
        let playing = transport.player.is_playing();
        if recording && playing {
            transport.player.pause();
        }
        let playing = transport.player.is_playing();
        let was_at_start = self.playhead.is_zero();
        if !recording && (playing || transport.was_playing && transport.dragging.is_none()) {
            self.playhead = transport.player.position();
        }
        let millis = u64::try_from(self.playhead.as_millis()).unwrap_or(u64::MAX);
        self.shared_playhead.store(millis, Ordering::SeqCst);
        if transport.was_playing != playing || was_at_start != self.playhead.is_zero() {
            cx.notify();
        }
        transport.was_playing = playing;
        let shown = transport.player.take_picture();
        // Without clips no picture says when the playhead has moved on.
        let redraw = shown.is_some() || self.layout.clips.is_empty();
        if let Some(shown) = shown
            && !self.layout.clips.is_empty()
        {
            let had_error = self.preview.error.is_some();
            match &shown.picture {
                Ok(picture) => {
                    self.preview.error = None;
                    self.preview.show(Some(picture.clone()), window);
                }
                Err(error) => {
                    self.preview.error = Some(messages::picture(error));
                    self.preview.show(None, window);
                    // The file may be gone.
                    cx.defer_in(window, Self::look_for_files);
                }
            }
            if had_error || self.preview.error.is_some() {
                cx.notify();
            }
            if self.measure.is_some() {
                // The next redraw begins once this one is on the screen.
                cx.on_next_frame(window, move |this, _, _| {
                    if let Some(measure) = &mut this.measure {
                        measure.shown(&shown);
                    }
                });
            }
        }
        if playing && self.strip_turns() {
            cx.notify();
        }
        self.measure_step(redraw, cx);
        redraw
    }

    fn measure_step(&mut self, redraws: bool, cx: &mut Context<Self>) {
        let (Some(measure), Some(transport)) = (&mut self.measure, &mut self.transport) else {
            return;
        };
        let recording = self.recording.is_some();
        let player = &mut transport.player;
        let (length, position) = (player.length(), player.position());
        match measure.step(length, position, player.is_playing(), redraws) {
            Next::Nothing => {}
            Next::Seek(time) if !recording => {
                self.playhead = time;
                let millis = u64::try_from(self.playhead.as_millis()).unwrap_or(u64::MAX);
                self.shared_playhead.store(millis, Ordering::SeqCst);
                player.seek(time);
            }
            Next::Scrub(time) if !recording => {
                self.playhead = time;
                let millis = u64::try_from(self.playhead.as_millis()).unwrap_or(u64::MAX);
                self.shared_playhead.store(millis, Ordering::SeqCst);
                player.scrub(time);
            }
            Next::Play if !recording => {
                player.reset_statistics();
                player.play();
            }
            Next::Seek(_) | Next::Scrub(_) | Next::Play => {}
            Next::Quit => {
                let report =
                    measure.report(player.length(), player.statistics(), player.playback_size());
                println!("{report}");
                player.pause();
                cx.quit();
            }
        }
    }

    fn select(&mut self, selection: Option<Item>, cx: &mut Context<Self>) {
        self.selection.set(selection);
        cx.notify();
    }

    fn apply(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Err(error)) = self.edit(window, cx, |editor| editor.apply(edit)) {
            self.message = Some(messages::edit(&error));
        }
    }

    /// Deletes what is selected, as one step.
    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // There is nothing to delete at a cut without a transition.
        if let Some(Item::Transition(clip)) = self.selection.single()
            && self
                .layout
                .clip(clip)
                .is_none_or(|clip| clip.transition.is_none())
        {
            return;
        }
        let items = self.selection.items().to_vec();
        // With what goes along with its clip, and each thing once.
        let mut all: HashSet<Item> = items.iter().copied().collect();
        for item in &items {
            match *item {
                Item::Clip(id) => all.extend(self.layout.anchored_to(id)),
                Item::Sound(id) => all.extend(self.layout.texts_of_comment(id)),
                _ => {}
            }
        }
        let attached = all.len() - items.len();
        let said = match self.selection.single() {
            // A comment takes its texts along.
            Some(Item::Sound(_)) if attached > 0 => {
                Some(t!("deleted_with_texts", count = attached))
            }
            Some(_) => match attached {
                0 => None,
                1 => Some(t!("deleted_with_one")),
                count => Some(t!("deleted_with_many", count = count)),
            },
            None if items.is_empty() => return,
            None => Some(t!("deleted_several", count = all.len())),
        };
        let edit = Edit::Delete(items);
        self.apply(edit, window, cx);
        if self.message.is_none() && !self.busy {
            // The cut of a deleted transition is not left selected.
            self.select(None, cx);
            self.deleted = said.map(Cow::into_owned);
        }
    }

    /// The film time an edit "at the playhead" means. While the film plays, the playhead
    /// runs on past the picture: it is what is shown.
    fn seen_time(&self) -> Duration {
        match &self.transport {
            Some(transport) if transport.player.is_playing() => transport.player.shown_time(),
            _ => self.playhead,
        }
    }

    /// What copying and duplicating act on: the thing selected, or the clips that several
    /// selected things stand for. `None` without a selection, and if several hold something
    /// that is not a clip, of which none is then taken.
    fn selection_to_act_on(&mut self, cx: &mut Context<Self>) -> Option<Vec<Item>> {
        match self.selection.single() {
            Some(item) => Some(vec![item]),
            None if self.selection.is_empty() => None,
            None => {
                let clips = self.selected_clips(cx)?;
                Some(clips.into_iter().map(Item::Clip).collect())
            }
        }
    }

    /// Keeps what is selected to be pasted. `false` if there is nothing to keep.
    fn copy_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(items) = self.selection_to_act_on(cx) else {
            return false;
        };
        let Some(editor) = self.editor.as_ref().filter(|_| !self.busy) else {
            return false;
        };
        lock(editor).copy(&items)
    }

    fn cut_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.copy_selected(cx) {
            self.delete_selected(window, cx);
        }
    }

    /// Pastes what was copied and selects it, as something just added.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Asked again while it is under way: done afterwards, so that no paste is lost.
        if let Some(again) = &mut self.pasting {
            *again += 1;
            return;
        }
        if self.busy || self.editor.is_none() {
            return;
        }
        self.pasting = Some(0);
        let at = self.seen_time();
        self.perform(async move { Ok(Some(Action::Paste { at })) }, window, cx);
    }

    /// Cuts the clip at the playhead in two. With a clip selected, the second part is then.
    fn split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.layout.clips.is_empty() {
            return;
        }
        let at = self.seen_time();
        match self.edit(window, cx, |editor| editor.apply(Edit::Split { at })) {
            Some(Ok(second)) => {
                // Too short a part shortens the transition into it, which moves the cut.
                if let Some(Item::Clip(id)) = second
                    && let Some(cut) = self.layout.clip(id).map(|clip| clip.start)
                    && cut != self.playhead
                {
                    self.set_playhead(cut, window, cx);
                }
                if self.selection.single().is_some() {
                    self.select(second, cx);
                }
            }
            Some(Err(error)) => self.message = Some(messages::edit(&error)),
            _ => {}
        }
    }

    /// Puts copies of the selected clips behind the last of them and selects the copies.
    fn duplicate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(items) = self.selection_to_act_on(cx) else {
            return;
        };
        let clips = items.iter().map(|&item| match item {
            Item::Clip(clip) => Some(clip),
            _ => None,
        });
        let Some(clips) = clips.collect() else {
            return;
        };
        let before = self.layout.clips.iter().map(|clip| clip.id).collect();
        let edit = Edit::Duplicate { clips };
        match self.edit(window, cx, |editor| editor.apply(edit)) {
            Some(Ok(_)) => self.select_new_clips(&before, cx),
            Some(Err(error)) => self.message = Some(messages::edit(&error)),
            None => {}
        }
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, Editor::undo);
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, Editor::redo);
    }

    fn show_project(&mut self, project: ProjectInfo, window: &mut Window) {
        // Another question than before is asked again, even if the last one was put off.
        if project.missing != self.project.missing {
            self.ask_for_missing = true;
        }
        self.project = project;
        window.set_window_title(&match &self.project.name {
            Some(name) => format!("{name} – {}", t!("window_title")),
            None => t!("window_title").into_owned(),
        });
    }

    /// Shows "saved" once that is true.
    fn watch_saving(&self, cx: &mut Context<Self>) {
        let Some(save) = self.save.clone() else {
            return;
        };
        if save.state() != SaveState::Saving {
            return;
        }
        let wait = cx.background_executor().spawn(async move { save.wait() });
        cx.spawn(async move |this, cx| {
            wait.await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// Each loudness is heard as soon as it is measured.
    fn watch_loudness(&mut self, cx: &mut Context<Self>) {
        let Some(measuring) = self.measuring.clone() else {
            return;
        };
        let seen = self.loudness_known;
        if self.waiting_for_loudness || (!measuring.is_busy() && measuring.finished() == seen) {
            return;
        }
        self.waiting_for_loudness = true;
        let wait = cx
            .background_executor()
            .spawn(async move { measuring.wait_for_more(seen) });
        cx.spawn(async move |this, cx| {
            let finished = wait.await;
            this.update(cx, |this, cx| {
                this.waiting_for_loudness = false;
                this.loudness_known = finished;
                this.loudness_measured(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Hands the player the film as it sounds now. Only the sound is other than before, so
    /// nothing pauses.
    fn loudness_measured(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        // An action holds the editor; the film is read anew when it is done.
        if self.busy {
            return;
        }
        let film = self.crop.preview(lock(&editor).film());
        if let Some(transport) = &mut self.transport {
            transport.set_film(film);
        }
        // A file may have changed meanwhile.
        self.watch_loudness(cx);
        cx.notify();
    }

    fn choose_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let playhead = self.playhead;
        let chosen = project::choose_files(cx);
        self.perform(
            async move {
                let paths = chosen.await?;
                Ok((!paths.is_empty()).then(|| Action::for_files(paths, playhead)))
            },
            window,
            cx,
        );
    }

    /// Starts recording a spoken comment, or stops it and places the sound.
    fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording.is_some() {
            self.stop_recording(window, cx);
            return;
        }
        if self.busy || self.editor.is_none() {
            return;
        }
        if self.layout.clip_at(self.playhead).is_none() {
            self.message = Some(t!("error_no_clip").into_owned());
            cx.notify();
            return;
        }
        if let Some(transport) = &mut self.transport
            && transport.player.is_playing()
        {
            transport.player.pause();
            self.playhead = transport.player.position();
        }
        self.remember_playhead();
        match Recording::start() {
            Ok(recording) => {
                self.recording = Some(recording);
                self.message = None;
            }
            Err(MicError::Missing) => {
                self.message = Some(t!("error_no_microphone").into_owned());
            }
            Err(MicError::Refused) => {
                self.message = Some(t!("error_microphone_refused").into_owned());
            }
        }
        cx.notify();
    }

    fn stop_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recording) = self.recording.take() else {
            return;
        };
        let at = self.playhead;
        let path = std::env::temp_dir().join(format!(
            "clint-comment-{}.wav",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|since| since.as_millis())
                .unwrap_or(0)
        ));
        if recording.finish(&path).is_err() {
            let _ = std::fs::remove_file(&path);
            self.message = Some(t!("error_no_microphone").into_owned());
            cx.notify();
            return;
        }
        self.perform(
            async move { Ok(Some(Action::AddComment { path, at })) },
            window,
            cx,
        );
    }

    fn choose_sounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.playhead;
        let chosen = project::choose_files(cx);
        self.perform(
            async move {
                let paths = chosen.await?;
                Ok((!paths.is_empty()).then_some(Action::AddSounds { paths, at }))
            },
            window,
            cx,
        );
    }

    fn choose_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.playhead;
        let chosen = project::choose_files(cx);
        self.perform(
            async move {
                let paths = chosen.await?;
                Ok((!paths.is_empty()).then_some(Action::AddOverlays { paths, at }))
            },
            window,
            cx,
        );
    }

    /// Waits for the user's choice, carries it out in the background and shows the result.
    fn perform(
        &mut self,
        choice: impl Future<Output = Result<Option<Action>, String>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.editor.clone() else {
            return;
        };
        self.end_adjusting(window, cx);
        // A drag that is under way cannot end its step while the editor is busy.
        self.end_trim(window, cx);
        self.busy = true;
        self.message = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = match choice.await {
                Ok(Some(action)) => {
                    this.update(cx, |this, cx| {
                        this.message = Some(t!("loading").into_owned());
                        cx.notify();
                    })
                    .ok();
                    let task = cx
                        .background_executor()
                        .spawn(async move { carry_out(&editor, action) });
                    Ok(Some(task.await))
                }
                Ok(None) => Ok(None),
                Err(message) => Err(message),
            };
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.message = None;
                match outcome {
                    Ok(Some(outcome)) => this.take(outcome, window, cx),
                    Ok(None) => {}
                    Err(message) => this.message = Some(message),
                }
                if let Some(again @ 1..) = this.pasting.take() {
                    this.paste(window, cx);
                    this.pasting = Some(again - 1);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Notices originals that were moved away or came back since the project was opened,
    /// so that they can be looked for.
    fn look_for_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(editor) = self.editor.clone() else {
            return;
        };
        let changed = lock(&editor).look_for_files();
        if changed {
            self.strip.retry_thumbnails();
            self.look.retry();
            self.film_changed(window, cx);
        }
    }

    fn export_film(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.look_for_files(window, cx);
        // The editor refuses too, but the user need not choose a file name first.
        if !self.project.missing.is_empty() {
            self.message = Some(messages::missing_for_export(&self.project.missing));
            self.ask_for_missing = true;
            cx.notify();
            return;
        }
        let (shape, rate) = (self.layout.aspect_ratio, self.layout.frame_rate);
        let length = self.layout.length;
        let dialog = cx.new(|cx| ExportDialog::new(shape, rate, length, cx));
        cx.subscribe_in(&dialog, window, |this, _, chosen, window, cx| {
            window.close_dialog(cx);
            this.export_as(chosen, window, cx)
        })
        .detach();
        ExportDialog::open(dialog, window, cx);
    }

    /// Asks for the file and exports the film into it as chosen.
    fn export_as(
        &mut self,
        chosen: &export_dialog::Chosen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chosen = *chosen;
        let name = self.project.name.clone();
        let target = export::choose_target(
            &name.unwrap_or_else(|| t!("suggested_name").into_owned()),
            cx,
        );
        self.perform(
            async move {
                let target = target.await.transpose()?;
                Ok(target.map(|target| Action::Export { target, chosen }))
            },
            window,
            cx,
        );
    }

    fn take(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((job, target)) = outcome.export {
            let bar = cx.new(|cx| ExportBar::start(job, target, cx));
            cx.subscribe_in(&bar, window, |this, _, _: &export::Closed, window, cx| {
                this.export = None;
                // A failed export may have been for a file that is gone.
                this.look_for_files(window, cx);
                cx.notify();
            })
            .detach();
            self.export = Some(bar);
        }
        self.message = outcome.message;
        if let Some(recent) = outcome.recent {
            self.recent = recent;
            self.draft_to_delete = None;
        }
        // Names of clips mean nothing in another project.
        if outcome.switched {
            // What an agent asked for was meant for the project that was open.
            self.drop_agent_asks();
            self.drop_speech();
            self.selection.set(None);
            self.playhead = Duration::ZERO;
            self.remember_playhead();
            self.zoom_to_fit(cx);
        }
        if outcome.switched || outcome.found {
            self.strip.retry_thumbnails();
            self.look.retry();
            self.with_sound.clear();
        }
        self.film_changed(window, cx);
        self.tell_about_crash(window, cx);
        if let Some(item) = outcome.added {
            self.show_added(item, window, cx);
            if let Some(before) = &outcome.clips_before {
                self.select_new_clips(before, cx);
            }
            if let Some(measure) = &mut self.measure {
                measure.start();
            }
        }
    }

    /// Selects what was just added and puts the playhead at its start. A sound starts where
    /// the playhead is.
    fn show_added(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        self.selection.set(Some(item));
        let start = match item {
            // Where its own picture has taken over.
            Item::Clip(id) => {
                let index = self.layout.clips.iter().position(|clip| clip.id == id);
                index.map(|i| self.layout.clips[i].start + transition::incoming(&self.layout, i))
            }
            Item::Text(id) => {
                let text = self.layout.text(id);
                text.map(|text| text.start)
            }
            Item::Sound(_) | Item::Transition(_) => None,
            Item::Overlay(id) => self.layout.overlay(id).map(|overlay| overlay.start),
        };
        if let Some(start) = start {
            self.set_playhead(start, window, cx);
        }
    }

    /// The actions on top: what can be added, the project, and the way out as a film.
    fn header(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let idle = !self.busy && self.editor.is_some() && self.recording.is_none();
        let has_clips = !self.layout.clips.is_empty();
        let width = window.viewport_size().width;
        let add = |id: &'static str, icon: IconName, label: Cow<'_, str>| {
            let button = Button::new(id).icon(icon).disabled(!idle);
            if width < ADD_ROOM {
                button.tooltip(label.into_owned())
            } else {
                button.label(label.into_owned())
            }
        };
        // Its full name is too long for the button.
        let (comment_label, comment_tooltip) = if self.recording.is_some() {
            (t!("stop"), t!("stop_recording"))
        } else {
            (t!("comment"), t!("record_comment"))
        };
        let media = add("add-media", IconName::ImagePlus, t!("add_media"))
            .loading(self.busy)
            .on_click(cx.listener(|this, _, window, cx| this.choose_media(window, cx)));
        let sound = add("add-sound", IconName::Music, t!("add_sound"))
            .on_click(cx.listener(|this, _, window, cx| this.choose_sounds(window, cx)));
        let comment = add("record-comment", IconName::Mic, comment_label)
            .tooltip(comment_tooltip.into_owned())
            .disabled(self.busy || self.editor.is_none())
            .on_click(cx.listener(|this, _, window, cx| this.toggle_recording(window, cx)));
        let title_card = add("add-title-card", IconName::Captions, t!("add_title_card"))
            .on_click(cx.listener(|this, _, window, cx| this.add_title_card(window, cx)));
        let text = add("add-text", IconName::Type, t!("text"))
            .disabled(!idle || !has_clips)
            .on_click(cx.listener(|this, _, window, cx| this.add_text(window, cx)));
        let overlay = add("add-overlay", IconName::Layers2, t!("overlay"))
            .disabled(!idle || !has_clips)
            .on_click(cx.listener(|this, _, window, cx| this.choose_overlays(window, cx)));
        let undo = Button::new("undo")
            .ghost()
            .icon(IconName::Undo2)
            .tooltip(t!("undo_keys").into_owned())
            .disabled(!idle || !self.can_undo)
            .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)));
        let redo = Button::new("redo")
            .ghost()
            .icon(IconName::Redo2)
            .tooltip(t!("redo_keys").into_owned())
            .disabled(!idle || !self.can_redo)
            .on_click(cx.listener(|this, _, window, cx| this.redo(window, cx)));
        let exporting = self
            .export
            .as_ref()
            .is_some_and(|bar| bar.read(cx).running());
        let export = Button::new("export")
            .icon(IconName::Clapperboard)
            .label(t!("start_export").into_owned())
            .tooltip(t!("export_film").into_owned())
            .disabled(!idle || exporting || !has_clips)
            .on_click(cx.listener(|this, _, window, cx| this.export_film(window, cx)));
        // One button stands out: the next step. In an empty film that is on the start screen.
        let export = if has_clips { export.primary() } else { export };
        div()
            .flex()
            .items_center()
            .map(|header| {
                if width < NARROW {
                    header.gap_1()
                } else {
                    header.gap_2()
                }
            })
            .child(media)
            .child(sound)
            .child(comment)
            .child(title_card)
            .child(text)
            .child(overlay)
            .child(div().flex_1())
            .child(self.project_menu(window, cx))
            .child(undo)
            .child(redo)
            .child(export)
    }

    /// Says what went with a deleted clip, and offers to bring it back.
    fn deleted_notice(&self, cx: &mut Context<Self>) -> Option<Div> {
        let said = self.deleted.clone()?;
        let undo = Button::new("undo-delete")
            .label(t!("undo").into_owned())
            .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)));
        Some(div().flex().items_center().gap_3().child(said).child(undo))
    }

    /// The actions between the preview and the film strip, with playback in the middle.
    fn controls(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wordless = window.viewport_size().width < NARROW;
        let act = |id: &'static str, icon: IconName, label: Cow<'_, str>| {
            let button = Button::new(id).ghost().icon(icon);
            if wordless {
                button
            } else {
                button.label(label.into_owned())
            }
        };
        let split = act("split", IconName::SquareSplitHorizontal, t!("split"))
            .tooltip(t!("split_keys").into_owned())
            .disabled(self.busy || self.layout.clips.is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.split(window, cx)));
        let delete = act("delete", IconName::Trash, t!("delete"))
            .tooltip(t!("delete_keys").into_owned())
            .disabled(self.busy || self.selection.is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.delete_selected(window, cx)));
        let playback = self.transport.as_ref().map(|transport| {
            transport.controls(
                self.playhead,
                self.layout.length,
                &self.places,
                self.recording_holds(),
                cx,
            )
        });
        // Both sides grow alike, which keeps playback in the middle.
        let side = || div().flex_1().min_w_0().flex().items_center().gap_1();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(side().child(split).child(delete))
            .children(playback)
            .child(
                side()
                    .justify_end()
                    .child(self.aspect_picker(cx))
                    .child(self.zoom_buttons(window, cx)),
            )
    }

    /// What the window has to say, over the lower end of the preview, so that nothing moves.
    fn notices(&self, cx: &mut Context<Self>) -> Option<Div> {
        let card = |cx: &App| {
            div()
                // Long texts wrap in a small window.
                .min_w_0()
                .max_w(px(640.))
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().popover)
                .text_color(cx.theme().popover_foreground)
                .shadow_md()
        };
        let deleted = self.deleted_notice(cx);
        let new_version = self.new_version_notice(cx);
        let close = |id: &'static str, hide: fn(&mut Self)| {
            Button::new(id)
                .ghost()
                .small()
                .icon(IconName::X)
                .tooltip(t!("close").into_owned())
                .on_click(cx.listener(move |this, _, _, cx| {
                    hide(this);
                    cx.notify();
                }))
        };
        let row = |content: AnyElement, close: Option<Button>| {
            card(cx)
                .flex()
                .items_center()
                .gap_3()
                .child(content)
                .children(close)
        };
        let said = |text: String| div().flex_1().min_w_0().child(text).into_any_element();
        let mut notices: Vec<Div> = Vec::new();
        if let Some(ask) = &self.agent_ask {
            let what = ask.consent.clone();
            let accept = Button::new("mcp-accept")
                .primary()
                .label(t!("mcp_accept").into_owned())
                .disabled(self.busy)
                .on_click(cx.listener(|this, _, window, cx| this.accept_agent(window, cx)));
            let refuse = Button::new("mcp-refuse")
                .label(t!("mcp_refuse").into_owned())
                .on_click(cx.listener(|this, _, window, cx| this.refuse_agent(window, cx)));
            notices.push(
                card(cx)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(t!("mcp_consent_title").into_owned())
                    .child(what)
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(refuse)
                            .child(accept),
                    ),
            );
        }
        if let Some(notice) = deleted {
            let close = close("close-deleted", |this| this.deleted = None);
            notices.push(row(notice.into_any_element(), Some(close)));
        }
        if let Some(message) = self.message.clone() {
            // While files are read there is nothing to close, only to wait for.
            let close = (!self.busy).then(|| close("close-message", |this| this.message = None));
            notices.push(row(said(message), close));
        } else if let Some(error) = self.preview.error.clone() {
            notices.push(row(said(error), None));
        }
        if let Some(problem) = self.sound_problem.clone() {
            let close = close("close-sound-problem", |this| this.sound_problem = None);
            notices.push(row(said(problem), Some(close)));
        }
        if let Some((notice, dismiss)) = new_version {
            notices.push(row(notice, Some(dismiss)));
        }
        if notices.is_empty() {
            return None;
        }
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(12.))
                .px_3()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .children(
                    notices
                        .into_iter()
                        .map(|notice| div().w_full().flex().justify_center().child(notice)),
                ),
        )
    }

    /// Moves the playhead by `frames` pictures of the preview.
    fn step_frames(&mut self, frames: i32, window: &mut Window, cx: &mut Context<Self>) {
        let way = Duration::from_secs(1) * frames.unsigned_abs() / PREVIEW_RATE.per_second();
        let to = if frames < 0 {
            self.playhead.saturating_sub(way)
        } else {
            self.playhead + way
        };
        self.set_playhead(to, window, cx);
    }
}

fn carry_out(editor: &Mutex<Editor>, action: Action) -> Outcome {
    let mut editor = lock(editor);
    let mut outcome = Outcome::default();
    let renews_recent = matches!(
        action,
        Action::Resume { .. }
            | Action::Open(_)
            | Action::NewProject
            | Action::DeleteDraft(_)
            | Action::SaveAs(_)
    );
    let result = match action {
        Action::AddFiles { paths, playhead } => {
            report(editor.add_files(&paths, playhead), &mut outcome)
        }
        Action::AddOverlays { paths, at } => report(editor.add_overlays(&paths, at), &mut outcome),
        Action::AddSounds { paths, at } => report(editor.add_sounds(&paths, at), &mut outcome),
        Action::AddComment { path, at } => {
            // Recording, the sound and its texts are one undo step. So the window listens
            // here, without the progress and the way to cancel that listening has elsewhere.
            editor.begin_step();
            let result = editor
                .apply(Edit::AddComment {
                    path: path.clone(),
                    at,
                })
                .map(|item| {
                    outcome.added = item;
                    if let Some(Item::Sound(sound)) = item {
                        let _ = editor.apply(Edit::RecogniseComment { sound });
                    }
                })
                .map_err(|error| messages::edit(&error))
                .and_then(|()| match (editor.recognition_problem(), outcome.added) {
                    (Some(problem), Some(Item::Sound(sound))) => Err(messages::recognition(
                        &problem,
                        SpeechSource::Comment(sound),
                    )),
                    _ => Ok(()),
                });
            editor.end_step();
            let _ = std::fs::remove_file(&path);
            result
        }
        Action::Relocate { from, to } => editor
            .apply(Edit::Relocate { from, to })
            .map(|_| outcome.found = true)
            .map_err(|error| messages::edit(&error)),
        Action::Resume {
            data_folder,
            anew,
            project,
        } => {
            // Even if the last project cannot be opened, a new one is.
            outcome.switched = true;
            let resumed = if anew {
                editor.start_anew(&data_folder);
                Ok(())
            } else {
                editor.resume(&data_folder)
            };
            match project {
                // What became of the last one does not matter then.
                Some(project) => editor
                    .open(&project)
                    .map_err(|error| messages::project(&error)),
                None => resumed.map_err(|error| match error {
                    ProjectError::InUse { .. } => t!("error_already_open").into_owned(),
                    error => messages::project(&error),
                }),
            }
        }
        Action::Open(path) => {
            let opened = editor.open(&path);
            // A damaged draft is set aside and an empty one is open instead.
            outcome.switched = matches!(opened, Ok(()) | Err(ProjectError::Damaged { .. }));
            opened.map_err(|error| messages::project(&error))
        }
        Action::NewProject => editor
            .new_project()
            .map(|()| outcome.switched = true)
            .map_err(|error| messages::project(&error)),
        Action::DeleteDraft(path) => editor
            .delete_draft(&path)
            .map_err(|error| messages::project(&error)),
        Action::BringBack => editor
            .bring_back()
            .map(|()| outcome.found = true)
            .map_err(|error| messages::project(&error)),
        // Only copies the film: it is written without holding the editor.
        Action::Export { target, chosen } => {
            let job = editor
                .export(&target)
                .with_preset(chosen.preset)
                .with_codec(chosen.codec)
                .with_frame_rate(chosen.frame_rate);
            outcome.export = Some((job, target));
            Ok(())
        }
        Action::Paste { at } => {
            let before = editor.layout().clips.iter().map(|clip| clip.id).collect();
            editor
                .apply(Edit::Paste { at })
                .map(|item| {
                    outcome.added = item;
                    outcome.clips_before = Some(before);
                })
                .map_err(|error| messages::edit(&error))
        }
        Action::AgentCopy { edit, reply } => {
            let result = (editor.apply(edit))
                .map(|_| ())
                .map_err(|error| messages::edit(&error));
            let verdict = match &result {
                Ok(()) => Verdict::Accepted,
                Err(said) => Verdict::Failed(said.clone()),
            };
            let _ = reply.send(verdict);
            result
        }
        Action::SaveAs(path) => editor
            .save_as(&path)
            .map_err(|error| messages::project(&error)),
    };
    outcome.message = result.err();
    if renews_recent {
        outcome.recent = Some(editor.recent_projects());
    }
    outcome
}

/// What adding files leaves for the window: the first is selected, and each one that was
/// left out is named.
fn report(added: editor::Added, outcome: &mut Outcome) -> Result<(), String> {
    outcome.added = added.items.first().copied();
    let problems: Vec<String> = added.refused.iter().map(messages::edit).collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// A panic in an earlier task must not lock the user out of the film.
fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.places.clear();
        // Keys are lost when the focused element disappears.
        if window.focused(cx).is_none() {
            self.focus.focus(window, cx);
        }
        self.sync_crop(window, cx);
        self.sync_title_card(window, cx);
        self.sync_text(window, cx);
        self.sync_overlay(window, cx);
        self.sync_length_slider(window, cx);
        self.sync_level_sliders(window, cx);
        self.sync_transition_slider(window, cx);
        // An empty film asks what it starts with where the preview will be.
        let stage = if self.layout.clips.is_empty() && self.editor.is_some() {
            self.start_screen(window, cx).into_any_element()
        } else {
            self.preview_with_handles(cx).into_any_element()
        };
        let stage = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .child(stage)
            .children(self.notices(cx));
        let middle = div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_3()
            .child(stage)
            .children(self.panel(window, cx));
        div()
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, _: &DeleteSelected, window, cx| {
                    this.delete_selected(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &Split, window, cx| this.split(window, cx)))
            .on_action(cx.listener(|this, _: &Duplicate, window, cx| this.duplicate(window, cx)))
            .on_action(cx.listener(|this, _: &CopySelected, _, cx| {
                this.copy_selected(cx);
            }))
            .on_action(
                cx.listener(|this, _: &CutSelected, window, cx| this.cut_selected(window, cx)),
            )
            .on_action(cx.listener(|this, _: &PasteCopied, window, cx| this.paste(window, cx)))
            .on_action(cx.listener(|this, _: &SelectAllClips, _, cx| this.select_all_clips(cx)))
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo(window, cx)))
            .on_action(cx.listener(|this, _: &Deselect, window, cx| {
                // Dragged clips are only let go of: they stay, and stay selected.
                if this.strip.dragged_clips(cx).is_some() {
                    cx.stop_active_drag(window);
                    this.strip.leave_clips();
                    cx.notify();
                    return;
                }
                // Colours tried with the sliders are given up, what stays selected.
                if this.cancel_colours(window, cx) {
                    return;
                }
                // What is dragged otherwise goes back to where it was.
                if this.cancel_drag(window, cx) {
                    return;
                }
                // First out of choosing a part, the clip stays selected.
                if this.cropping().is_some() {
                    this.end_cropping(window, cx);
                    return;
                }
                // Escape also lets go of what the mouse holds.
                let held = this.strip.holds_in_lane();
                if held {
                    this.select(None, cx);
                }
                this.release_held(window, cx);
                this.end_trim(window, cx);
                this.end_scrub(&MouseUpEvent::default(), window, cx);
                if this.recording.is_some() {
                    this.toggle_recording(window, cx);
                } else {
                    this.select(None, cx);
                }
            }))
            .on_modifiers_changed(cx.listener(|this, _, window, cx| this.snap_again(window, cx)))
            .on_action(cx.listener(|this, _: &TogglePlay, window, cx| this.toggle_play(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| this.zoom_in(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| this.zoom_out(window, cx)))
            .on_action(cx.listener(|this, _: &ZoomFit, _, cx| this.zoom_to_fit(cx)))
            .on_action(
                cx.listener(|this, _: &PreviousFrame, window, cx| this.step_frames(-1, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &NextFrame, window, cx| this.step_frames(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousSecond, window, cx| {
                this.step_frames(-(PREVIEW_RATE.per_second() as i32), window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextSecond, window, cx| {
                this.step_frames(PREVIEW_RATE.per_second() as i32, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToStart, window, cx| {
                this.set_playhead(Duration::ZERO, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ToEnd, window, cx| {
                this.set_playhead(this.layout.length, window, cx)
            }))
            // Capture: a click in the ruler stops the bubble, so the release would otherwise
            // never end the scrub and playback could not start.
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, window, cx| {
                this.release_held(window, cx);
                if event.button == MouseButton::Left {
                    this.end_scrub(event, window, cx);
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.release_held(window, cx);
                    this.end_scrub(event, window, cx);
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(Self::end_scrub))
            // Files from the file manager, wherever they are let go.
            .on_drop(cx.listener(|this, files: &ExternalPaths, window, cx| {
                this.add_files(files.paths().to_vec(), window, cx)
            }))
            .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .size_full()
            .flex()
            .flex_col()
            .map(|content| {
                if strip::is_low(window) {
                    content.gap_2()
                } else {
                    content.gap_3()
                }
            })
            .p(MARGIN)
            .child(self.header(window, cx))
            .children(self.missing_files(cx))
            .child(middle)
            .child(self.controls(window, cx))
            .child(self.film_area(window, cx))
            .children(self.export.clone())
            .children(self.speech.clone())
    }
}
