//! The native bar and the keyboard shortcut guide share one command list.
//! Keep menu items alive while playing. Rebuild only when a submenu changes shape.
use anyhow::Result;
use muda::{
    accelerator::Accelerator, CheckMenuItem, Menu, MenuItem, PredefinedMenuItem as Native, Submenu,
};
use serde::Deserialize;
use std::collections::HashMap;
use tao::window::Window;

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct Item {
    id: String,
    text: String,
    shortcut: Option<String>,
    checked: Option<bool>,
    disabled: bool,
    children: Vec<Item>,
}
impl Item {
    fn same_structure(&self, other: &Self) -> bool {
        self.id == other.id
            && self.checked.is_some() == other.checked.is_some()
            // Clearing a Mac accelerator in-place can leave its old key
            // equivalent active while the user is typing in the Find field.
            && (!cfg!(target_os = "macos") || self.shortcut.is_some() == other.shortcut.is_some())
            && self.children.len() == other.children.len()
            && self
                .children
                .iter()
                .zip(&other.children)
                .all(|(a, b)| a.same_structure(b))
    }
    fn accelerator(&self) -> Result<Option<Accelerator>> {
        Ok(self.shortcut.as_deref().map(str::parse).transpose()?)
    }
    fn title(&self) -> String {
        self.text.replace('&', "&&")
    }
}
enum Handle {
    Action(MenuItem),
    Toggle(CheckMenuItem),
    Group(Submenu),
    System(Native),
}
pub struct Menus {
    bar: Menu,
    items: HashMap<String, Handle>,
    last: Vec<Item>,
}
impl Menus {
    pub fn new(bar: Menu, _window: &Window) -> Result<Self> {
        #[cfg(target_os = "windows")]
        unsafe {
            use tao::platform::windows::WindowExtWindows;
            bar.init_for_hwnd(_window.hwnd() as _)?;
        }
        #[cfg(target_os = "linux")]
        {
            use tao::platform::unix::WindowExtUnix;
            bar.init_for_gtk_window(_window.gtk_window(), _window.default_vbox())?;
        }
        Ok(Self {
            bar,
            items: HashMap::new(),
            last: vec![],
        })
    }
    fn build(&mut self, parent: Option<&Submenu>, item: &Item) -> Result<()> {
        let title = item.title();
        let enabled = !item.disabled;
        let id = item.id.as_str();
        if !item.children.is_empty() {
            let group = Submenu::with_id(id, title, enabled);
            for child in &item.children {
                self.build(Some(&group), child)?;
            }
            match parent {
                Some(p) => p.append(&group)?,
                None => self.bar.append(&group)?,
            }
            self.items.insert(id.into(), Handle::Group(group));
            return Ok(());
        }
        let Some(parent) = parent else {
            anyhow::bail!("Expected a non-empty top level menu");
        };
        if id.is_empty() {
            parent.append(&Native::separator())?;
            return Ok(());
        }
        let special = match id {
            "hide" => Some(Native::hide(Some(&title))),
            "hideOthers" => Some(Native::hide_others(Some(&title))),
            "showAll" => Some(Native::show_all(Some(&title))),
            #[cfg(target_os = "macos")]
            "bringAll" => Some(Native::bring_all_to_front(Some(&title))),
            #[cfg(target_os = "macos")]
            "minimize" => Some(Native::minimize(Some(&title))),
            #[cfg(target_os = "macos")]
            "zoomWindow" => Some(Native::maximize(Some(&title))),
            #[cfg(target_os = "macos")]
            "paste" => Some(Native::paste(Some(&title))),
            #[cfg(target_os = "macos")]
            "cut" => Some(Native::cut(Some(&title))),
            _ => None,
        };
        let handle = if let Some(native) = special {
            parent.append(&native)?;
            Handle::System(native)
        } else if let Some(checked) = item.checked {
            let toggle = CheckMenuItem::with_id(id, title, enabled, checked, item.accelerator()?);
            parent.append(&toggle)?;
            Handle::Toggle(toggle)
        } else {
            let command = MenuItem::with_id(id, title, enabled, item.accelerator()?);
            parent.append(&command)?;
            Handle::Action(command)
        };
        self.items.insert(id.into(), handle);
        Ok(())
    }
    fn update(&self, new: &Item, old: &Item) -> Result<()> {
        let Some(handle) = self.items.get(&new.id) else {
            return Ok(());
        };
        macro_rules! update_common {
            ($h:expr) => {{
                if new.text != old.text {
                    $h.set_text(new.title());
                }
                if new.disabled != old.disabled {
                    $h.set_enabled(!new.disabled);
                }
            }};
        }
        match handle {
            Handle::Group(g) => {
                update_common!(g);
                for (n, o) in new.children.iter().zip(&old.children) {
                    self.update(n, o)?;
                }
            }
            Handle::Action(h) => {
                update_common!(h);
                if new.shortcut != old.shortcut {
                    h.set_accelerator(new.accelerator()?)?;
                }
            }
            Handle::Toggle(h) => {
                update_common!(h);
                let checked = new.checked.unwrap();
                if h.is_checked() != checked {
                    h.set_checked(checked);
                }
                if new.shortcut != old.shortcut {
                    h.set_accelerator(new.accelerator()?)?;
                }
            }
            Handle::System(h) => {
                if new.text != old.text {
                    h.set_text(new.title());
                }
            }
        }
        Ok(())
    }
    pub fn sync(&mut self, items: Vec<Item>) -> Result<()> {
        if self.last.len() != items.len()
            || !self
                .last
                .iter()
                .zip(&items)
                .all(|(a, b)| a.same_structure(b))
        {
            for _ in self.bar.items() {
                self.bar.remove_at(0);
            }
            self.items.clear();
            for node in &items {
                self.build(None, node)?;
            }
            #[cfg(target_os = "macos")]
            {
                self.bar.init_for_nsapp();
                if let Some(Handle::Group(group)) = self.items.get("windowMenu") {
                    group.set_as_windows_menu_for_nsapp();
                }
                if let Some(Handle::Group(group)) = self.items.get("helpMenu") {
                    group.set_as_help_menu_for_nsapp();
                }
            }
        } else {
            for (n, o) in items.iter().zip(&self.last) {
                self.update(n, o)?;
            }
        }
        self.last = items;
        Ok(())
    }
}
