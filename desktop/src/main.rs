#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
mod audio;
mod language;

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
    Devices,
    SetLanguage {
        language: String,
    },
    Choose,
    Clear,
    Start {
        live: bool,
        speakers: bool,
        device: Option<String>,
    },
    Stop,
    Copy {
        text: String,
    },
    Save {
        text: String,
        format: String,
    },
}
#[derive(Debug)]
enum Message {
    Command(Action),
    File(PathBuf),
    Ui(Value),
    Done(Result<(), JobFailure>),
}
fn send(proxy: &EventLoopProxy<Message>, value: Value) {
    let _ = proxy.send_event(Message::Ui(value));
}
#[derive(Debug)]
struct JobFailure {
    key: &'static str,
    detail: String,
}

fn job(
    proxy: &EventLoopProxy<Message>,
    file: Option<PathBuf>,
    speakers: bool,
    device: Option<String>,
    stop: Arc<AtomicBool>,
) -> Result<(), JobFailure> {
    let mut session = engine(speakers, file.is_none()).map_err(|error| JobFailure {
        key: "modelError",
        detail: format!("{error:#}"),
    })?;
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let emit = |ev| {
        send(
            proxy,
            match ev {
                Update::Text(t) => json!({"event":"text","segments":t.segments}),
                Update::FileProgress(pos, total) => {
                    json!({"event":"progress","pos":pos,"total":total})
                }
                Update::Listening => json!({"event":"listening"}),
                Update::Meter(peak) => json!({"event":"meter","peak":peak}),
            },
        )
    };
    if let Some(path) = file {
        audio::file(&path, &mut session, &stop, emit).map_err(|error| JobFailure {
            key: "fileError",
            detail: format!("{error:#}"),
        })
    } else {
        audio::record(device.as_deref(), &mut session, stop, emit).map_err(|error| {
            let key = error
                .downcast_ref::<audio::CaptureIssue>()
                .map_or("micError", |issue| issue.key());
            JobFailure {
                key,
                detail: format!("{error:#}"),
            }
        })
    }
}

struct App {
    language: Language,
    selection: Option<PathBuf>,
    running: Option<Arc<AtomicBool>>,
    clipboard: Option<arboard::Clipboard>,
}
impl App {
    fn select(&mut self, proxy: &EventLoopProxy<Message>, path: PathBuf) {
        if self.running.is_none() && path.is_file() {
            send(
                proxy,
                json!({"event":"file","name":path.file_name().unwrap_or_default().to_string_lossy(),"size":path.metadata().map_or(0,|m|m.len())}),
            );
            self.selection = Some(path);
        }
    }
    fn act(&mut self, proxy: &EventLoopProxy<Message>, action: Action) -> Result<()> {
        match action {
            Action::Ready | Action::Devices => {
                send(proxy, json!({"event":"devices","names":audio::devices()}));
                if matches!(action, Action::Ready) {
                    send(proxy, json!({"event":"about","notice":NOTICE}));
                }
            }
            Action::SetLanguage { language } => self.language.set(&language)?,
            Action::Stop => {
                if let Some(flag) = &self.running {
                    flag.store(true, Ordering::Release)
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
                    "json" => ("JSON", "json"),
                    _ => (self.language.text("plain"), "txt"),
                };
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(name, &[ext])
                    .set_file_name(format!("{}.{ext}", self.language.text("transcript")))
                    .save_file()
                {
                    std::fs::write(path, text).context("Could not save transcript")?;
                    send(proxy, json!({"event":"toast","key":"saved"}));
                }
            }
            _ if self.running.is_some() => (),
            Action::Clear => self.selection = None,
            Action::Choose => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        self.language.text("audio"),
                        &[
                            "wav", "mp3", "m4a", "flac", "aac", "ogg", "aiff", "aif", "caf", "mp4",
                            "mkv",
                        ],
                    )
                    .pick_file()
                {
                    self.select(proxy, path);
                }
            }
            Action::Start {
                live,
                speakers,
                device,
            } => {
                let path = if live {
                    None
                } else {
                    Some(
                        self.selection
                            .clone()
                            .context("Select an audio file first")?,
                    )
                };
                let stop = Arc::new(AtomicBool::new(false));
                self.running = Some(stop.clone());
                let p = proxy.clone();
                thread::spawn(move || {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        job(&p, path, speakers, device, stop)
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
        }
        Ok(())
    }
}

fn desktop() -> Result<()> {
    let event_loop = EventLoopBuilder::<Message>::with_user_event().build();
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
    let ipc = proxy.clone();
    let drop_proxy = proxy.clone();
    let language = Language::load();
    let html = include_str!("../ui/index.html")
        .replacen("lang=\"en\"", &format!("lang=\"{}\"", language.code()), 1)
        .replace("/*CATALOG*/", language::CATALOG)
        .replace("<!--APP_ICON-->", include_str!("../../assets/icon.svg"))
        .replace("/*CSS*/", include_str!("../ui/style.css"))
        .replace("/*JS*/", include_str!("../ui/app.js"));
    let builder = WebViewBuilder::new()
        .with_html(html)
        .with_navigation_handler(|url| {
            url == "about:blank" || url.starts_with("data:text/html") || url == "http://localhost/"
        })
        .with_ipc_handler(move |req| {
            if let Ok(action) = serde_json::from_str(req.body()) {
                let _ = ipc.send_event(Message::Command(action));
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
                    if let Some(path) = paths.into_iter().next() {
                        let _ = drop_proxy.send_event(Message::File(path));
                    }
                }
                _ => {}
            }
            true
        });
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
    let mut app = App {
        language,
        selection: None,
        running: None,
        clipboard: None,
    };
    event_loop.run(move |event, _, control| {
        *control = ControlFlow::Wait;
        let _keep_alive = &window;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if let Some(flag) = &app.running {
                    flag.store(true, Ordering::Release);
                }
                *control = ControlFlow::Exit;
            }
            Event::UserEvent(msg) => match msg {
                Message::Command(cmd) => {
                    let failure = match cmd {
                        Action::SetLanguage { .. } => "languageError",
                        Action::Save { .. } => "saveError",
                        Action::Copy { .. } => "copyError",
                        Action::Start { .. } => "fileError",
                        _ => "processingError",
                    };
                    let starting = matches!(cmd, Action::Start { .. });
                    if let Err(e) = app.act(&proxy, cmd) {
                        send(
                            &proxy,
                            json!({
                                "event": if starting { "error" } else { "toast" },
                                "key":failure, "detail":format!("{e:#}")
                            }),
                        );
                    }
                }
                Message::File(path) => app.select(&proxy, path),
                Message::Ui(value) => {
                    let _ = web.evaluate_script(&format!("window.receive({value})"));
                }
                Message::Done(result) => {
                    app.running = None;
                    match result {
                        Ok(()) => send(&proxy, json!({"event":"done"})),
                        Err(e) => send(
                            &proxy,
                            json!({"event":"error","key":e.key,"detail":e.detail}),
                        ),
                    }
                }
            },
            _ => {}
        }
    })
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
                if let Update::Text(t) = ev {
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
