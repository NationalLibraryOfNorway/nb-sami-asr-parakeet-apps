// WebView data URLs do not provide persistent origin storage on all platforms.
// Keep the existing interface language file in the user's native configuration directory.
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::{fs, io};

pub const CATALOG: &str = include_str!("../ui/locales.json");
type Strings = BTreeMap<String, String>;
static TEXT: LazyLock<BTreeMap<String, Strings>> =
    LazyLock::new(|| serde_json::from_str(CATALOG).expect("Invalid embedded language catalog"));

pub struct Language(&'static str);

impl Language {
    fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join("no.nb.samiscribe").join("language"))
    }

    fn from_tag(tag: &str) -> Option<Self> {
        TEXT.get_key_value(tag).map(|(key, _)| Self(key.as_str()))
    }

    fn read(path: &Path) -> Option<Self> {
        let value = fs::read_to_string(path).ok()?;
        Self::from_tag(value.trim())
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|path| Self::read(&path))
            .unwrap_or(Self("en"))
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, self.0)
    }

    pub fn set(&mut self, tag: &str) -> Result<()> {
        *self = Self::from_tag(tag).context("Unsupported language")?;
        self.write(&Self::path().context("Configuration directory unavailable")?)?;
        Ok(())
    }

    pub fn code(&self) -> &'static str {
        self.0
    }

    pub fn text(&self, key: &str) -> &'static str {
        &TEXT[self.0][key]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_match_english() {
        assert_eq!(TEXT.keys().collect::<Vec<_>>(), ["en", "nb", "nn", "se"]);
        assert!(!CATALOG.to_lowercase().contains("</script"));
        for (locale, translations) in TEXT.iter() {
            assert!(translations.keys().eq(TEXT["en"].keys()), "{locale}");
            for (key, value) in translations {
                assert!(!value.trim().is_empty(), "{locale}/{key}");
                for token in ["{n}", "{size}"] {
                    assert_eq!(
                        value.matches(token).count(),
                        TEXT["en"][key].matches(token).count(),
                        "{locale}/{key}"
                    );
                }
            }
        }
        assert_ne!(TEXT["nb"]["speaker"], TEXT["nn"]["speaker"]);
    }

    #[test]
    fn language_round_trip_and_invalid_input() {
        let dir = std::env::temp_dir().join(format!("sami-language-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("language");
        assert!(Language::from_tag("not-a-locale").is_none());
        for tag in ["se", "nb", "nn", "en"] {
            Language::from_tag(tag).unwrap().write(&path).unwrap();
            assert_eq!(Language::read(&path).unwrap().code(), tag);
        }
        fs::write(&path, "invalid").unwrap();
        assert!(Language::read(&path).is_none());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
