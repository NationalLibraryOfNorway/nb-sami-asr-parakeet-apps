//! Persist preferences and, only by explicit opt-in, the last ten audio paths.
use crate::language::{Language, CATALOG};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tao::{dpi::LogicalSize, event_loop::EventLoopWindowTarget, window::WindowBuilder};
use wry::WebViewBuilder;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub remember: bool,
    pub format: String,
    pub device: String,
    pub timestamps: bool,
    pub speakers: bool,
    pub confidence: bool,
    pub follow: bool,
    pub speed: f64,
    pub skip: u32,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            remember: false,
            format: "txt".into(),
            device: String::new(),
            timestamps: true,
            speakers: false,
            confidence: false,
            follow: true,
            speed: 1.,
            skip: 5,
        }
    }
}

impl Preferences {
    fn valid(&self) -> bool {
        matches!(self.format.as_str(), "txt" | "srt" | "vtt" | "json")
            && [0.5, 0.75, 1., 1.25, 1.5, 2.].contains(&self.speed)
            && matches!(self.skip, 5 | 10 | 15 | 30)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub prefs: Preferences,
    pub recent: Vec<PathBuf>,
}

impl Settings {
    fn path() -> Result<PathBuf> {
        Ok(dirs::config_dir()
            .context("No configuration directory")?
            .join("no.nb.samiscribe")
            .join("settings.json"))
    }
    fn read(path: &Path) -> Self {
        let mut settings: Self = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if !settings.prefs.valid() {
            return Self::default();
        }
        if !settings.prefs.remember {
            settings.recent.clear();
        }
        settings.recent.truncate(10);
        settings
    }
    pub fn load() -> Self {
        Self::path().map(|p| Self::read(&p)).unwrap_or_default()
    }
    fn write(&self, path: &Path) -> Result<()> {
        let parent = path.parent().context("Missing settings directory")?;
        std::fs::create_dir_all(parent)?;
        let tmp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(tmp.as_file(), self)?;
        tmp.persist(path)?;
        Ok(())
    }
    pub fn save(&self) -> Result<()> {
        self.write(&Self::path()?)
    }
    pub fn update(&mut self, prefs: Preferences) -> Result<()> {
        ensure!(prefs.valid(), "Invalid settings");
        if !prefs.remember {
            self.recent.clear();
        }
        self.prefs = prefs;
        Ok(())
    }
    pub fn remember(&mut self, path: &Path) {
        if self.prefs.remember && path.to_str().is_some() {
            self.recent.retain(|p| p != path);
            self.recent.insert(0, path.into());
            self.recent.truncate(10);
        }
    }
    pub fn event(&self, language: &Language) -> Value {
        let recent: Vec<_> = self.recent.iter().map(|p| p.to_string_lossy()).collect();
        json!({"event":"preferences","prefs":self.prefs,"recent":recent,
            "language":language.code(),"platform":std::env::consts::OS,"version":env!("CARGO_PKG_VERSION")})
    }
}

// Use a separate, focusable OS window. The settings page receives only preferences,
// microphone names and translation data, never the active transcript or file paths.
pub struct Panel {
    pub web: wry::WebView,
    pub window: tao::window::Window,
}
impl Panel {
    pub fn new(
        target: &EventLoopWindowTarget<crate::Message>,
        proxy: tao::event_loop::EventLoopProxy<crate::Message>,
        lang: &Language,
    ) -> Result<Self> {
        let window = WindowBuilder::new()
            .with_title(lang.text("settingsTitle"))
            .with_inner_size(LogicalSize::new(530., 435.))
            .with_min_inner_size(LogicalSize::new(450., 390.))
            .build(target)?;
        let html = include_str!("../ui/settings.html").replace("/*CATALOG*/", CATALOG);
        let builder = WebViewBuilder::new()
            .with_html(html)
            .with_navigation_handler(crate::local_url)
            .with_ipc_handler(move |request| {
                if let Ok(
                    action @ (crate::Action::PanelReady
                    | crate::Action::PanelClose
                    | crate::Action::ApplySettings { .. }
                    | crate::Action::Forget),
                ) = serde_json::from_str(request.body())
                {
                    let _ = proxy.send_event(crate::Message::Command(action));
                }
            });
        #[cfg(target_os = "linux")]
        let web = {
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewBuilderExtUnix;
            builder.build_gtk(window.default_vbox().unwrap())?
        };
        #[cfg(not(target_os = "linux"))]
        let web = builder.build(&window)?;
        Ok(Self { window, web })
    }
    pub fn refresh(&self, lang: &Language, config: &Settings, devices: &[String]) {
        self.window.set_title(lang.text("settingsTitle"));
        let info = json!({"language":lang.code(),"prefs":config.prefs,
            "hasRecent":!config.recent.is_empty(),"devices":devices});
        let _ = self.web.evaluate_script(&format!("initialize({info})"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_confidence_is_opt_in_and_persists() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"prefs":{"timestamps":false}}"#)?;
        let mut settings = Settings::read(&path);
        assert!(!settings.prefs.confidence && !settings.prefs.timestamps);
        settings.prefs.confidence = true;
        settings.write(&path)?;
        assert!(Settings::read(&path).prefs.confidence);
        Ok(())
    }

    #[test]
    fn history_is_optional_bounded_and_clearable() -> Result<()> {
        let mut s = Settings::default();
        s.remember(Path::new("one"));
        assert!(s.recent.is_empty());
        s.prefs.remember = true;
        for i in 0..15 {
            s.remember(Path::new(&format!("test{i}")));
        }
        s.remember(Path::new("test10"));
        assert_eq!(s.recent.len(), 10);
        assert_eq!(s.recent[0], Path::new("test10"));
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        s.write(&path)?;
        assert_eq!(Settings::read(&path).recent, s.recent);
        s.update(Preferences::default())?;
        s.write(&path)?;
        assert!(!std::fs::read_to_string(&path)?.contains("test10"));
        assert!(s
            .update(Preferences {
                speed: 0.,
                ..Default::default()
            })
            .is_err());
        Ok(())
    }
}
