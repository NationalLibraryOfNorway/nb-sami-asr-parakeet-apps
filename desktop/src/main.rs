#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
mod audio;
mod batch;
mod batch_save;
mod language;
mod links;
mod menus;
mod playback;
mod settings;

use anyhow::{Context, Result};
use audio::Update;
use language::Language;
use sami::Session;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    env,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::WindowBuilder,
};
use wry::{DragDropEvent, WebViewBuilder};
const NOTICE: &str = include_str!("../../assets/NOTICE.txt");

fn engine(speakers: bool, live: bool) -> Result<Session> {
    let exe = env::current_exe()?;
    let bin = exe.parent().unwrap();
    let dir = env::var_os("SAMI_MODELS")
        .map(PathBuf::from)
        .or_else(|| {
            [
                bin.join("../Resources/models"),
                bin.join("models"),
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../models"),
            ]
            .into_iter()
            .find(|p| p.join("asr.gguf").is_file())
        })
        .context("Model files missing. Run python3 scripts/setup.py or reinstall Sámi Scribe.")?;
    Session::open(
        &dir.join("asr.gguf"),
        speakers.then(|| dir.join("diar.gguf")).as_deref(),
        live,
    )
}

#[derive(Deserialize, Debug)]
#[serde(tag = "cmd", rename_all = "camelCase")]
enum Action {
    Ready,
    Menus {
        items: Vec<menus::Item>,
    },
    Settings,
    PanelReady,
    PanelClose,
    ApplySettings {
        prefs: settings::Preferences,
        language: String,
    },
    Forget,
    Recent {
        index: usize,
    },
    Speed {
        speed: f64,
    },
    SaveRecording,
    Reset,
    FinishClose {
        quit: bool,
    },
    Zoom {
        factor: f64,
    },
    Window {
        action: String,
    },
    Browse {
        page: String,
    },
    CheckUpdates,
    Devices,
    SetLanguage {
        language: String,
    },
    Choose {
        #[serde(default)]
        add: bool,
    },
    AcceptFile {
        accept: bool,
    },
    Arrange {
        order: Vec<usize>,
    },
    Preview {
        index: usize,
        from: Option<f64>,
        #[serde(default)]
        play: bool,
    },
    Play {
        from: Option<f64>,
    },
    Pause,
    Seek {
        seconds: f64,
    },
    Clear,
    Start {
        live: bool,
        #[serde(default)]
        repeat: bool,
        #[serde(default)]
        append: bool,
        speakers: bool,
        device: Option<String>,
    },
    PauseRecording {
        paused: bool,
    },
    Stop,
    Copy {
        text: String,
    },
    Save {
        text: String,
        format: String,
    },
    SaveBatch {
        parts: Vec<String>,
        format: String,
    },
}
#[derive(Debug)]
enum Message {
    Command(Action),
    Menu(String),
    Inputs(Vec<String>),
    Files(Vec<PathBuf>),
    Ui(Value),
    Done(Result<Option<playback::Source>, JobFailure>),
}
fn send(proxy: &EventLoopProxy<Message>, value: Value) {
    let _ = proxy.send_event(Message::Ui(value));
}
#[derive(Debug)]
struct JobFailure {
    key: &'static str,
    detail: String,
}

#[derive(Clone, Default)]
struct JobControl {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

enum Input {
    Files(Vec<PathBuf>),
    Replay(Arc<playback::Source>),
    Microphone {
        device: Option<String>,
        previous: Option<Arc<playback::Source>>,
    },
}

impl Input {
    // Use the entire stored clip, including trailing silence, regardless of
    // the playback position or the last recognized word.
    fn offset(&self) -> f64 {
        if let Self::Microphone {
            previous: Some(previous),
            ..
        } = self
        {
            if let playback::Source::Recording { samples, rate } = previous.as_ref() {
                return samples.len() as f64 / *rate as f64;
            }
        }
        0.
    }
}

fn capture_event(update: Update, offset: f64) -> Value {
    match update {
        Update::Text(mut t) => {
            for segment in &mut t.segments {
                segment.start += offset;
                segment.end += offset;
            }
            json!({"event":"text","segments":t.segments})
        }
        Update::FileProgress(pos, total) => json!({"event":"progress","pos":pos,"total":total}),
        Update::Listening => json!({"event":"listening","offset":offset}),
        Update::ResumeFailed => json!({"event":"resumeFailed"}),
        Update::Paused(paused) => json!({"event":"recordingPaused","paused":paused}),
        Update::Meter(peak, seconds) => {
            json!({"event":"meter","peak":peak,"elapsed":offset+seconds})
        }
    }
}

fn job(
    proxy: &EventLoopProxy<Message>,
    input: Input,
    speakers: bool,
    control: JobControl,
) -> Result<Option<playback::Source>, JobFailure> {
    let open = |live| {
        engine(speakers, live).map_err(|error| JobFailure {
            key: "modelError",
            detail: format!("{error:#}"),
        })
    };
    if control.stop.load(Ordering::Acquire) {
        return Ok(None);
    }
    let offset = input.offset();
    let emit = |ev| send(proxy, capture_event(ev, offset));
    let file_error = |error| JobFailure {
        key: "fileError",
        detail: format!("{error:#}"),
    };
    match input {
        Input::Replay(recording) => {
            playback::transcribe_recording(&recording, &mut open(false)?, &control.stop, emit)
                .map(|_| None)
                .map_err(file_error)
        }
        Input::Files(paths) => batch::run(
            &paths,
            &control.stop,
            |path| audio::file(path, &mut open(false)?, &control.stop, emit).map_err(file_error),
            |event| send(proxy, event),
        )
        .map(|()| None),
        Input::Microphone { device, previous } => {
            let mut session = open(true)?;
            let take = audio::record(
                device.as_deref(),
                &mut session,
                control.stop,
                control.paused,
                emit,
            )
            .map_err(|error| {
                let key = error
                    .downcast_ref::<audio::CaptureIssue>()
                    .map_or("micError", |issue| issue.key());
                JobFailure {
                    key,
                    detail: format!("{error:#}"),
                }
            })?;
            // Keep the original in Player until a complete replacement is ready.
            match (previous, take) {
                (Some(previous), Some(take)) => audio::append_recording(&previous, take)
                    .map(Some)
                    .map_err(|error| JobFailure {
                        key: "appendError",
                        detail: format!("{error:#}"),
                    }),
                (_, take) => Ok(take),
            }
        }
    }
}

struct App {
    language: Language,
    settings: settings::Settings,
    inputs: Vec<String>,
    scanning: bool,
    files: batch::Queue,
    player: playback::Player,
    running: Option<JobControl>,
    clipboard: Option<arboard::Clipboard>,
}
impl App {
    // Core Audio and other device drivers can take an unbounded time to respond.
    // Keep both windows usable with the system input while a single probe runs.
    fn refresh_inputs(&mut self, proxy: &EventLoopProxy<Message>) {
        if self.scanning || self.running.is_some() {
            return;
        }
        let p = proxy.clone();
        self.scanning = thread::Builder::new()
            .name("input-discovery".into())
            .spawn(move || {
                let inputs = std::panic::catch_unwind(audio::devices).unwrap_or_default();
                let _ = p.send_event(Message::Inputs(inputs));
            })
            .is_ok();
    }

    fn notify_preferences(&self, proxy: &EventLoopProxy<Message>) {
        send(proxy, self.settings.event(&self.language));
    }
    fn save_settings(&self, proxy: &EventLoopProxy<Message>) -> Result<()> {
        self.notify_preferences(proxy);
        self.settings.save()
    }
    fn destination(&self, name: &str, ext: &str) -> Result<Option<PathBuf>> {
        let fallback = if ext == "wav" {
            "recordingName"
        } else {
            "transcript"
        };
        let stem = match self.files.paths() {
            [] => self.language.text(fallback),
            [path] => path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(self.language.text(fallback)),
            _ => self.language.text("batchFolder"),
        };
        let Some(mut path) = rfd::FileDialog::new()
            .add_filter(name, &[ext])
            .set_file_name(format!("{stem}.{ext}"))
            .save_file()
        else {
            return Ok(None);
        };
        if path.extension().is_none() {
            path.set_extension(ext);
            anyhow::ensure!(!path.exists(), "A file with this extension already exists");
        }
        self.files.check_destination(&path)?;
        Ok(Some(path))
    }
    fn select(
        &mut self,
        proxy: &EventLoopProxy<Message>,
        paths: Vec<PathBuf>,
        add: bool,
    ) -> Result<()> {
        if self.running.is_none() {
            let offer = self.files.offer(paths, add)?;
            self.player.pause();
            send(proxy, offer);
        }
        Ok(())
    }
    fn load_selection(&mut self, proxy: &EventLoopProxy<Message>, add: bool) {
        let file = self.files.current().to_owned();
        let source = self.player.load(Some(playback::Source::File(file)));
        send(proxy, self.files.file_event(source, add));
    }
    fn act(&mut self, proxy: &EventLoopProxy<Message>, action: Action) -> Result<()> {
        match action {
            Action::Ready => {
                send(proxy, json!({"event":"about","notice":NOTICE}));
                self.notify_preferences(proxy);
                self.refresh_inputs(proxy);
            }
            Action::Devices => self.refresh_inputs(proxy),
            Action::SetLanguage { language } => {
                self.language.set(&language)?;
                self.notify_preferences(proxy);
            }
            Action::ApplySettings { prefs, language } => {
                self.settings.update(prefs)?;
                self.language.set(&language)?;
                self.save_settings(proxy)?;
            }
            Action::Forget => {
                self.settings.recent.clear();
                self.save_settings(proxy)?;
            }
            Action::Recent { index } => {
                if let Some(path) = self.settings.recent.get(index).cloned() {
                    if path.is_file() {
                        self.select(proxy, vec![path], false)?;
                    } else {
                        self.settings.recent.remove(index);
                        self.save_settings(proxy)?;
                        send(proxy, json!({"event":"toast","key":"recentMissing"}));
                    }
                }
            }
            Action::Speed { speed } => self.player.set_speed(speed),
            Action::Browse { page } => links::browse(&page)?,
            Action::CheckUpdates => {
                let p = proxy.clone();
                thread::spawn(move || {
                    let result = links::check().ok();
                    send(&p, json!({"event":"updates","result":result}));
                });
            }
            Action::SaveRecording => {
                if let Some(path) = self.destination("WAV", "wav")? {
                    let p = proxy.clone();
                    self.player.export_recording(path, move |result| {
                        let status = if result.is_ok() { "saved" } else { "error" };
                        send(
                            &p,
                            json!({"event":"saveResult","kind":"wav","status":status}),
                        );
                    });
                } else {
                    send(
                        proxy,
                        json!({"event":"saveResult","kind":"wav","status":"cancel"}),
                    );
                }
            }
            Action::PauseRecording { paused } => {
                if let Some(control) = &self.running {
                    control.paused.store(paused, Ordering::Release);
                }
            }
            Action::Stop => {
                if let Some(control) = &self.running {
                    control.stop.store(true, Ordering::Release);
                }
            }
            Action::Copy { text } => {
                if self.clipboard.is_none() {
                    self.clipboard = Some(arboard::Clipboard::new()?)
                }
                self.clipboard.as_mut().unwrap().set_text(text)?;
                send(proxy, json!({"event":"toast","key":"copied"}));
            }
            Action::Save { text, format } => {
                let (name, ext) = match format.as_str() {
                    "srt" => (self.language.text("subtitles"), "srt"),
                    "vtt" => ("WebVTT", "vtt"),
                    "json" => ("JSON", "json"),
                    _ => (self.language.text("plain"), "txt"),
                };
                let saved = if let Some(path) = self.destination(name, ext)? {
                    let mut tmp =
                        tempfile::NamedTempFile::new_in(path.parent().context("No folder")?)?;
                    std::io::Write::write_all(&mut tmp, text.as_bytes())?;
                    tmp.persist(path)?;
                    true
                } else {
                    false
                };
                send(
                    proxy,
                    json!({"event":"saveResult","kind":ext,"status":if saved {"saved"}else{"cancel"}}),
                );
            }
            Action::SaveBatch { format, parts } => {
                // After cancellation, save only the processed prefix of the queue.
                let paths = self
                    .files
                    .paths()
                    .get(..parts.len())
                    .filter(|paths| !paths.is_empty())
                    .context("Invalid transcript count")?;
                anyhow::ensure!(
                    matches!(format.as_str(), "txt" | "srt" | "vtt" | "json"),
                    "Unsupported export format"
                );
                let parent = rfd::FileDialog::new()
                    .set_title(self.language.text("batchDestination"))
                    .pick_folder();
                if let Some(directory) = parent {
                    let folder = self.language.text("batchFolder").to_owned();
                    let sources = paths.to_vec();
                    let p = proxy.clone();
                    thread::Builder::new().name("batch-save".into()).spawn(move || {
                        let event = match batch_save::save(&directory, &sources, &parts, &format, &folder) {
                            Ok(saved) => json!({"event":"saveResult","kind":format,"status":"saved",
                                "folder":saved.file_name().unwrap_or_default().to_string_lossy()}),
                            Err(_) => json!({"event":"saveResult","kind":format,"status":"error","key":"saveError"}),
                        };
                        send(&p, event);
                    })?;
                } else {
                    send(
                        proxy,
                        json!({"event":"saveResult","kind":format,"status":"cancel"}),
                    );
                }
            }
            Action::AcceptFile { accept } => {
                if let Some((add, imported)) = self.files.accept(accept && self.running.is_none()) {
                    for path in imported.iter().rev() {
                        self.settings.remember(path);
                    }
                    self.load_selection(proxy, add);
                    if self.settings.prefs.remember {
                        self.save_settings(proxy)?;
                    }
                }
            }
            _ if self.running.is_some() => (),
            Action::Arrange { order } => {
                self.files.arrange(&order)?;
                self.load_selection(proxy, false);
            }
            Action::Preview { index, from, play } => {
                let file = self.files.focus(index)?.to_owned();
                let source = self.player.load(Some(playback::Source::File(file)));
                send(
                    proxy,
                    json!({"event":"preview","source":source,"index":index}),
                );
                if play {
                    self.player.play(from);
                } else if let Some(seconds) = from {
                    self.player.seek(seconds);
                }
            }
            Action::Play { from } => self.player.play(from),
            Action::Pause => self.player.pause(),
            Action::Seek { seconds } => self.player.seek(seconds),
            Action::Reset => {
                self.files = batch::Queue::default();
                self.player.load(None);
            }
            Action::Clear => {
                if !self.files.paths().is_empty() {
                    self.player.stop();
                } else {
                    self.player.load(None);
                }
            }
            Action::Choose { add } => {
                self.player.pause();
                if let Some(paths) = rfd::FileDialog::new()
                    .add_filter(
                        self.language.text("audio"),
                        &[
                            "wav", "mp3", "m4a", "flac", "aac", "ogg", "aiff", "aif", "caf", "mp4",
                            "mkv",
                        ],
                    )
                    .pick_files()
                {
                    self.select(proxy, paths, add)?;
                }
            }
            Action::Start {
                live,
                repeat,
                append,
                speakers,
                device,
            } => {
                let recording = || {
                    self.player
                        .recording()
                        .context("Recording no longer available")
                };
                let input = match (live, repeat, append) {
                    (true, false, false) => Input::Microphone {
                        device,
                        previous: None,
                    },
                    (true, false, true) => Input::Microphone {
                        device,
                        previous: Some(recording()?),
                    },
                    (false, true, false) => Input::Replay(recording()?),
                    (false, false, false) => {
                        anyhow::ensure!(
                            !self.files.paths().is_empty(),
                            "Select an audio file first"
                        );
                        Input::Files(self.files.paths().to_vec())
                    }
                    _ => anyhow::bail!("Invalid recording mode"),
                };
                if live && !append {
                    self.files = batch::Queue::default();
                    self.player.load(None);
                } else {
                    self.player.stop();
                }
                let control = JobControl::default();
                self.running = Some(control.clone());
                let p = proxy.clone();
                thread::spawn(move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        job(&p, input, speakers, control)
                    }))
                    .unwrap_or_else(|_| {
                        Err(JobFailure {
                            key: "processingError",
                            detail: String::new(),
                        })
                    });
                    let _ = p.send_event(Message::Done(result));
                });
            }
            _ => unreachable!("window command handled by event loop"),
        }
        Ok(())
    }
}

fn local_url(url: String) -> bool {
    url == "about:blank" || url.starts_with("data:text/html") || url == "http://localhost/"
}
#[cfg(target_os = "macos")]
fn dock_guard(proxy: EventLoopProxy<Message>) {
    static PROXY: std::sync::OnceLock<EventLoopProxy<Message>> = std::sync::OnceLock::new();
    extern "C" fn request_quit() {
        if let Some(p) = PROXY.get() {
            let _ = p.send_event(Message::Menu("quit".into()));
        }
    }
    let _ = PROXY.set(proxy);
    extern "C" {
        fn guard_dock_quit(callback: extern "C" fn());
    }
    // Called on the main thread once Tao installs the NSApplication delegate.
    unsafe {
        guard_dock_quit(request_quit);
    }
}
fn desktop() -> Result<()> {
    let mut event_builder = EventLoopBuilder::<Message>::with_user_event();
    #[cfg(target_os = "windows")]
    let bar = muda::Menu::new();
    #[cfg(target_os = "windows")]
    {
        use tao::platform::windows::EventLoopBuilderExtWindows;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetAncestor, TranslateAcceleratorW, GA_ROOT, MSG,
        };
        let menu = bar.clone();
        event_builder.with_msg_hook(move |raw| unsafe {
            let msg = raw as *const MSG;
            let root = GetAncestor((*msg).hwnd, GA_ROOT);
            !root.is_null() && TranslateAcceleratorW(root, menu.haccel() as _, msg) != 0
        });
    }
    let event_loop = event_builder.build();
    #[cfg(not(target_os = "windows"))]
    let bar = muda::Menu::new();
    let window = WindowBuilder::new()
        .with_title("Sámi Scribe")
        .with_inner_size(LogicalSize::new(1110., 740.))
        .with_min_inner_size(LogicalSize::new(815., 590.))
        .build(&event_loop)?;
    #[cfg(target_os = "windows")]
    {
        use tao::platform::windows::{IconExtWindows, WindowExtWindows};
        if let Ok(icon) = tao::window::Icon::from_resource(1, None) {
            window.set_window_icon(Some(icon.clone()));
            window.set_taskbar_icon(Some(icon));
        }
    }
    let proxy = event_loop.create_proxy();
    let menu_proxy = proxy.clone();
    muda::MenuEvent::set_event_handler(Some(move |item: muda::MenuEvent| {
        let _ = menu_proxy.send_event(Message::Menu(item.id.0));
    }));
    let mut menus = menus::Menus::new(bar, &window)?;
    let mut panel: Option<settings::Panel> = None;
    let ipc = proxy.clone();
    let drop_proxy = proxy.clone();
    let language = Language::load();
    let html = include_str!("../ui/index.html")
        .replacen("lang=\"en\"", &format!("lang=\"{}\"", language.code()), 1)
        .replace("/*CATALOG*/", language::CATALOG)
        .replace("<!--APP_ICON-->", include_str!("../../assets/icon.svg"))
        .replace("/*CSS*/", include_str!("../ui/style.css"))
        .replace("/*QUEUE*/", include_str!("../ui/queue.js"))
        .replace("/*COMMANDS*/", include_str!("../ui/commands.js"))
        .replace("/*JS*/", include_str!("../ui/app.js"));
    let builder = WebViewBuilder::new()
        .with_html(html)
        .with_navigation_handler(local_url)
        .with_ipc_handler(move |req| {
            match serde_json::from_str(req.body()) {
                Ok(action) => {
                    let _ = ipc.send_event(Message::Command(action));
                }
                // Do not log the request itself. It may contain a transcript.
                Err(e) => eprintln!(
                    "Invalid command at line {}, column {}",
                    e.line(),
                    e.column()
                ),
            }
        })
        .with_drag_drop_handler(move |event| {
            match event {
                DragDropEvent::Enter { .. } => {
                    send(&drop_proxy, json!({"event":"drag","over":true}))
                }
                DragDropEvent::Leave => send(&drop_proxy, json!({"event":"drag","over":false})),
                DragDropEvent::Drop { paths, .. } => {
                    send(&drop_proxy, json!({"event":"drag","over":false}));
                    let _ = drop_proxy.send_event(Message::Files(paths));
                }
                _ => {}
            }
            true
        });
    #[cfg(target_os = "windows")]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        builder.with_browser_accelerator_keys(false)
    };
    #[cfg(target_os = "linux")]
    let web = {
        use gtk::{gdk_pixbuf::Pixbuf, prelude::GtkWindowExt};
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let png = include_bytes!("../../assets/icon.png");
        if let Ok(icon) = Pixbuf::from_read(std::io::Cursor::new(png.as_slice())) {
            window.gtk_window().set_icon(Some(&icon));
        }
        builder.build_gtk(window.default_vbox().unwrap())?
    };
    #[cfg(not(target_os = "linux"))]
    let web = builder.build(&window)?;
    let playback_proxy = proxy.clone();
    let mut app = App {
        language,
        settings: settings::Settings::load(),
        inputs: Vec::new(),
        scanning: false,
        files: batch::Queue::default(),
        player: playback::Player::new(move |event| send(&playback_proxy, event)),
        running: None,
        clipboard: None,
    };
    let mut ready = false;
    let handle = move |event: Event<'_, Message>,
                       target: &tao::event_loop::EventLoopWindowTarget<Message>,
                       control: &mut ControlFlow| {
        *control = ControlFlow::Wait;
        let show_main = || {
            window.set_visible(true);
            window.set_minimized(false);
            window.set_focus();
        };
        let request = |id: &str| send(&proxy, json!({"event":"command","id":id}));
        match event {
            #[cfg(target_os = "macos")]
            Event::Reopen { .. } => show_main(),
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if window_id != window.id() {
                    panel = None;
                    window.set_focus();
                } else if ready {
                    request("close")
                } else {
                    *control = ControlFlow::Exit;
                }
            }
            Event::UserEvent(msg) => match msg {
                Message::Menu(id) => {
                    if let Some(p) = &panel {
                        if p.window.is_focused() {
                            match id.as_str() {
                                "close" => {
                                    panel = None;
                                    window.set_focus();
                                    return;
                                }
                                "settings" => return,
                                "quit" => {
                                    panel = None;
                                }
                                _ => {}
                            }
                        }
                    }
                    if id != "quit"
                        && id != "close"
                        && (!window.is_visible() || !window.is_focused())
                    {
                        show_main();
                    }
                    request(&id);
                }
                Message::Command(Action::Menus { items }) => {
                    if let Err(e) = menus.sync(items) {
                        eprintln!("Menu: {e}");
                    }
                }
                Message::Command(Action::Settings) => {
                    if let Some(p) = &panel {
                        p.window.set_minimized(false);
                        p.window.set_focus();
                    } else {
                        match settings::Panel::new(target, proxy.clone(), &app.language) {
                            Ok(p) => panel = Some(p),
                            Err(e) => send(
                                &proxy,
                                json!({"event":"toast","key":"settingsError","detail":e.to_string()}),
                            ),
                        }
                    }
                }
                Message::Inputs(inputs) => {
                    app.scanning = false;
                    app.inputs = inputs;
                    send(&proxy, json!({"event":"devices","names":app.inputs}));
                    if let Some(p) = &panel {
                        p.refresh(&app.language, &app.settings, &app.inputs);
                    }
                }
                Message::Command(Action::PanelReady) => {
                    app.refresh_inputs(&proxy);
                    if let Some(p) = &panel {
                        p.refresh(&app.language, &app.settings, &app.inputs);
                    }
                }
                Message::Command(Action::PanelClose) => {
                    panel = None;
                    window.set_focus();
                }
                Message::Command(Action::FinishClose { quit }) => {
                    if app.running.is_none() {
                        panel = None;
                        if quit || !cfg!(target_os = "macos") {
                            *control = ControlFlow::Exit;
                        } else {
                            window.set_visible(false);
                        }
                    }
                }
                Message::Command(Action::Window { action }) => match action.as_str() {
                    "full" => window.set_fullscreen(if window.fullscreen().is_some() {
                        None
                    } else {
                        Some(tao::window::Fullscreen::Borderless(None))
                    }),
                    "minimize" => window.set_minimized(true),
                    "zoomWindow" => window.set_maximized(!window.is_maximized()),
                    "bringAll" => show_main(),
                    _ => {}
                },
                Message::Command(Action::Zoom { factor }) => {
                    let _ = web.zoom(factor.clamp(0.7, 2.));
                }
                Message::Command(cmd) => {
                    let file_command = match cmd {
                        Action::Choose { .. } => Some("choose"),
                        Action::Recent { .. } => Some("recent"),
                        Action::AcceptFile { .. } => Some("acceptFile"),
                        Action::Arrange { .. } => Some("arrange"),
                        Action::Preview { .. } => Some("preview"),
                        _ => None,
                    };
                    let failure = match cmd {
                        Action::SetLanguage { .. } => "languageError",
                        Action::ApplySettings { .. } | Action::Forget => "settingsError",
                        Action::Save { .. } | Action::SaveRecording | Action::SaveBatch { .. } => {
                            "saveError"
                        }
                        Action::Copy { .. } => "copyError",
                        Action::Start { append: true, .. } => "appendError",
                        Action::Start { .. } => "fileError",
                        _ if file_command.is_some() => "fileError",
                        Action::Browse { .. } => "linkError",
                        _ => "processingError",
                    };
                    if matches!(cmd, Action::Ready) && !ready {
                        ready = true;
                        #[cfg(target_os = "macos")]
                        dock_guard(proxy.clone());
                    }
                    let starting = matches!(cmd, Action::Start { .. });
                    let settings_changed = matches!(
                        cmd,
                        Action::ApplySettings { .. } | Action::SetLanguage { .. } | Action::Forget
                    );
                    let refresh_history = matches!(
                        cmd,
                        Action::AcceptFile { accept: true } | Action::Recent { .. }
                    ) && app.settings.prefs.remember;
                    if let Err(e) = app.act(&proxy, cmd) {
                        let event = if starting {
                            "error"
                        } else if failure == "saveError" {
                            "saveResult"
                        } else {
                            "toast"
                        };
                        send(
                            &proxy,
                            json!({
                                "event": event, "key":failure, "status":"error","detail":format!("{e:#}"),
                                "command":file_command
                            }),
                        );
                        if settings_changed {
                            if let Some(p) = &panel {
                                let _ = p.web.evaluate_script("saveFailed()");
                            }
                        }
                    } else if settings_changed || refresh_history {
                        if let Some(p) = &panel {
                            p.refresh(&app.language, &app.settings, &app.inputs);
                        }
                    }
                }
                Message::Files(paths) => {
                    let add = !app.files.paths().is_empty();
                    if let Err(e) = app.select(&proxy, paths, add) {
                        send(
                            &proxy,
                            json!({"event":"toast","key":"fileError","command":"choose","detail":format!("{e:#}")}),
                        );
                    }
                }
                Message::Ui(value) => {
                    let _ = web.evaluate_script(&format!("window.receive({value})"));
                }
                Message::Done(result) => {
                    app.running = None;
                    match result {
                        Ok(recording) => {
                            let source = recording.map(|audio| app.player.load(Some(audio)));
                            send(&proxy, json!({"event":"done","source":source}));
                        }
                        Err(e) => send(
                            &proxy,
                            json!({"event":"error","key":e.key,"detail":e.detail}),
                        ),
                    }
                }
            },
            _ => {}
        }
    };
    event_loop.run(handle)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.first().is_some_and(|s| s == "--transcribe") {
        let path = args
            .get(1)
            .context("--transcribe AUDIO [--speakers] [--live]")?;
        let mut session = engine(
            args.iter().any(|a| a == "--speakers"),
            args.iter().any(|a| a == "--live"),
        )?;
        let mut text = None;
        audio::file(
            Path::new(path),
            &mut session,
            &AtomicBool::new(false),
            |ev| {
                if let Update::Text(mut t) = ev {
                    // Word scores belong to the interactive view. Keep the
                    // command-line transcript identical to older exports.
                    for segment in &mut t.segments {
                        segment.confidence.clear();
                    }
                    text = Some(t)
                }
            },
        )?;
        println!("{}", serde_json::to_string(&text)?);
        Ok(())
    } else {
        desktop()
    }
}

#[cfg(test)]
mod recording_tests {
    use super::*;

    #[test]
    fn file_commands_keep_picker_defaults_and_local_preview_time() -> Result<()> {
        let decode = |value| serde_json::from_value::<Action>(value);
        assert!(matches!(
            decode(json!({"cmd":"choose"}))?,
            Action::Choose { add: false }
        ));
        assert!(matches!(
            decode(json!({"cmd":"choose","add":true}))?,
            Action::Choose { add: true }
        ));
        assert!(matches!(
            decode(json!({"cmd":"arrange","order":[2,0]}))?,
            Action::Arrange { order } if order == [2,0]
        ));
        assert!(matches!(
            decode(json!({"cmd":"preview","index":1,"from":1.25,"play":false}))?,
            Action::Preview {
                index: 1,
                from: Some(1.25),
                play: false
            }
        ));
        assert!(matches!(
            decode(json!({"cmd":"saveBatch","format":"srt","parts":["first","second"]}))?,
            Action::SaveBatch { format, parts } if format == "srt" && parts == ["first","second"]
        ));
        Ok(())
    }

    #[test]
    fn continuation_uses_pcm_clock_for_words_and_meter() {
        let input = Input::Microphone {
            device: None,
            previous: Some(Arc::new(playback::Source::Recording {
                rate: 48000,
                samples: vec![0; 216000],
            })),
        };
        let offset = input.offset();
        assert_eq!(offset, 4.5);
        assert_eq!(
            capture_event(Update::Meter(0., 0.75), offset)["elapsed"],
            5.25
        );
        let text = sami::Transcript {
            segments: vec![sami::Segment {
                start: 0.25,
                end: 1.,
                text: "Bures".into(),
                confidence: vec![Some(0.75)],
                speaker: 1,
                partial: true,
            }],
        };
        let event = capture_event(Update::Text(text), offset);
        assert_eq!(event["segments"][0]["start"], 4.75);
        assert_eq!(event["segments"][0]["end"], 5.5);
        assert_eq!(event["segments"][0]["partial"], true);
        assert_eq!(event["segments"][0]["confidence"], json!([0.75]));
        assert_eq!(capture_event(Update::Paused(true), offset)["paused"], true);
        assert_eq!(
            capture_event(Update::Paused(false), offset)["paused"],
            false
        );
    }
}
