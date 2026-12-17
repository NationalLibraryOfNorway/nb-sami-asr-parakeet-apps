//! Export original mic samples at the capture rate, unaffected by playback.
use super::Source;
use anyhow::{bail, ensure, Context, Result};
use std::io::{BufWriter, Write};
use std::path::Path;

pub(super) fn save(source: Option<&Source>, path: &Path) -> Result<()> {
    let Some(Source::Recording { rate, samples }) = source else {
        bail!("No microphone recording");
    };
    ensure!(!samples.is_empty(), "Empty microphone recording");
    let rate = u32::try_from(*rate)?;
    ensure!(rate > 0 && rate <= u32::MAX / 2, "Invalid sample rate");
    let size = u32::try_from(samples.len())?
        .checked_mul(2)
        .filter(|&n| n <= u32::MAX - 36)
        .context("Recording exceeds the 4 GiB WAV size limit")?;

    // Stage beside the destination so a disk error cannot truncate an
    // existing recording the user chose to replace.
    let parent = path.parent().context("Missing WAV destination directory")?;
    let temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut out = BufWriter::with_capacity(64 * 1024, temp.as_file());
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + size).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 2).to_le_bytes())?;
    out.write_all(b"\x02\0\x10\0data")?;
    out.write_all(&size.to_le_bytes())?;
    for sample in samples {
        out.write_all(&sample.to_le_bytes())?;
    }
    out.flush()?;
    drop(out);
    temp.as_file().sync_all()?;
    temp.persist(path).context("Could not save WAV file")?;
    Ok(())
}
