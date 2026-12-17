//! Network access is opt-in. No file names, transcript data or credentials leave
//! the app. A restricted repository can be viewed in the user's signed-in browser.
use anyhow::{Context, Result};
use std::time::Duration;
const REPO: &str = "NationalLibraryOfNorway/nb-sami-asr-parakeet-apps";
pub fn browse(page: &str) -> Result<()> {
    let path = match page {
        "latest" => "releases/latest",
        "issues" => "issues/new",
        "accuracy" => "#transcription-accuracy",
        _ => anyhow::bail!("Unknown help link"),
    };
    open::that_detached(format!("https://github.com/{REPO}/{path}"))?;
    Ok(())
}
fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.trim_start_matches('v').split('.');
    let result = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    parts.next().is_none().then_some(result)
}
pub fn check() -> Result<(String, bool)> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent(concat!("Sami-Scribe/", env!("CARGO_PKG_VERSION")))
        .build();
    let mut response = ureq::Agent::new_with_config(config)
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .call()?;
    let body = response
        .body_mut()
        .with_config()
        .limit(512 * 1024)
        .read_to_string()?;
    let v: serde_json::Value = serde_json::from_str(&body)?;
    let tag = v["tag_name"].as_str().context("No release tag")?;
    let latest = version(tag).context("Invalid release tag")?;
    Ok((
        tag.to_owned(),
        latest > version(env!("CARGO_PKG_VERSION")).unwrap(),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_release_versions() {
        assert!(version("v0.10.0") > version("0.4.0"));
        assert!(version("v0.4.1-rc.2").is_none());
        assert!(version("v1.2.3.4").is_none());
    }
}
