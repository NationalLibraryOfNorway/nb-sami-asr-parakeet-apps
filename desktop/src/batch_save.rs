//! Export one transcript per queued file without replacing an earlier export.

use anyhow::{ensure, Context, Result};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

fn forbidden(c: char) -> bool {
    c.is_control() || r#"<>:"/\|?*"#.contains(c)
}

fn reserve(directory: &Path, folder: &str) -> Result<PathBuf> {
    ensure!(
        !folder.trim().is_empty() && !folder.contains(forbidden) && !folder.ends_with(['.', ' ']),
        "Invalid export folder name"
    );
    let mut path = directory.join(folder);
    let mut next = 2usize;
    loop {
        // A separate exists() check would race another simultaneous export.
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                path = directory.join(format!("{folder} ({next})"));
                next += 1;
            }
            Err(e) => return Err(e).context("Could not create the export folder"),
        }
    }
}

fn filename(source: &Path, number: usize, total: usize, ext: &str) -> Result<String> {
    let width = total.to_string().len().max(2);
    let mut stem = source
        .file_stem()
        .context("Missing audio filename")?
        .to_string_lossy()
        .replace(forbidden, "_");
    // Reserve room for the sortable prefix and extension in a 255-byte component.
    while stem.len() > 255 - width - 2 - ext.len() {
        stem.pop();
    }
    Ok(format!("{number:0width$}-{stem}.{ext}"))
}

// Remove only the files we opened exclusively. If something else appeared
// in this folder during export, remove_dir will leave it alone.
struct Pending {
    path: PathBuf,
    files: Vec<PathBuf>,
    committed: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.committed {
            for path in &self.files {
                let _ = fs::remove_file(path);
            }
            let _ = fs::remove_dir(&self.path);
        }
    }
}

pub(crate) fn save(
    directory: &Path,
    sources: &[PathBuf],
    parts: &[String],
    ext: &str,
    folder: &str,
) -> Result<PathBuf> {
    ensure!(
        matches!(ext, "txt" | "srt" | "vtt" | "json"),
        "Invalid transcript format"
    );
    ensure!(
        !sources.is_empty() && sources.len() == parts.len(),
        "Expected one transcript per file"
    );
    let mut batch = Pending {
        path: reserve(directory, folder)?,
        files: Vec::new(),
        committed: false,
    };
    for (i, (source, part)) in sources.iter().zip(parts).enumerate() {
        let path = batch
            .path
            .join(filename(source, i + 1, sources.len(), ext)?);
        let mut file =
            File::create_new(&path).with_context(|| format!("Cannot create {}", path.display()))?;
        batch.files.push(path);
        file.write_all(part.as_bytes())?;
        file.sync_all()?;
    }
    batch.committed = true;
    Ok(batch.path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_queue_order_duplicate_stems_and_empty_transcripts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let inputs = [
            "z/Ášši.take.wav".into(),
            "quiet.mp3".into(),
            "a/Ášši.take.m4a".into(),
        ];
        let parts = ["Vuosttaš".into(), String::new(), "Maŋimuš".into()];
        let output = save(dir.path(), &inputs, &parts, "srt", "Teavsttat")?;
        assert_eq!(output, dir.path().join("Teavsttat"));
        assert_eq!(
            fs::read_to_string(output.join("01-Ášši.take.srt"))?,
            parts[0]
        );
        assert_eq!(fs::metadata(output.join("02-quiet.srt"))?.len(), 0);
        assert_eq!(
            fs::read_to_string(output.join("03-Ášši.take.srt"))?,
            parts[2]
        );
        Ok(())
    }

    #[test]
    fn preserves_existing_files_folders_and_prior_exports() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = dir.path().join("Text.wav");
        fs::write(&original, b"audio")?;
        fs::create_dir(dir.path().join("Text.wav (2)"))?;
        let sources = [original.clone()];
        let first = save(dir.path(), &sources, &["first".into()], "txt", "Text.wav")?;
        let second = save(dir.path(), &sources, &["second".into()], "txt", "Text.wav")?;
        assert_eq!(first, dir.path().join("Text.wav (3)"));
        assert_eq!(second, dir.path().join("Text.wav (4)"));
        assert_eq!(fs::read(&original)?, b"audio");
        assert_eq!(fs::read(first.join("01-Text.txt"))?, b"first");
        assert_eq!(fs::read(second.join("01-Text.txt"))?, b"second");
        Ok(())
    }

    #[test]
    fn rejects_bad_batches_and_rolls_back_after_a_partial_write() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let sources = ["file.wav".into(), PathBuf::new()];
        let parts = ["one".into(), "two".into()];
        assert!(save(dir.path(), &sources[..1], &parts, "txt", "A").is_err());
        assert!(save(dir.path(), &sources[..1], &parts[..1], "wav", "B").is_err());
        assert!(save(dir.path(), &sources[..1], &parts[..1], "vtt", "../C").is_err());
        assert!(save(dir.path(), &sources, &parts, "json", "D").is_err());
        assert_eq!(dir.path().read_dir()?.count(), 0);
        Ok(())
    }

    #[test]
    fn rollback_leaves_unrelated_files_alone() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = reserve(dir.path(), "Text")?;
        let own = path.join("01-a.txt");
        let other = path.join("other.txt");
        fs::write(&own, "incomplete")?;
        fs::write(&other, "keep")?;
        drop(Pending {
            path,
            files: vec![own.clone()],
            committed: false,
        });
        assert!(!own.exists());
        assert_eq!(fs::read_to_string(other)?, "keep");
        Ok(())
    }

    #[test]
    fn long_names_fit_and_hundreds_sort_lexically() -> Result<()> {
        let path = PathBuf::from(format!("N?{}.wav", "č".repeat(130)));
        let first = filename(&path, 1, 100, "vtt")?;
        assert!(first.starts_with("001-N_č"));
        assert!(first.len() <= 255 && first.ends_with(".vtt"));
        assert_eq!(filename(Path::new("x.wav"), 100, 100, "vtt")?, "100-x.vtt");
        Ok(())
    }
}
