//! Single ELF executable with a ZIP appended by scripts/release_linux.py.
//! No external unpacker, FUSE, elevated permissions or network access.
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::os::unix::{fs::DirBuilderExt, fs::PermissionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::{env, fs, io, io::Seek, io::SeekFrom, process::Command};

fn private_cache() -> Result<PathBuf> {
    let dir = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".cache")))
        .context("Set HOME or XDG_CACHE_HOME to a writable directory")?
        .join("sami-scribe");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let dir = dir.canonicalize()?;
    ensure!(
        !dir.to_string_lossy().contains([':', ';', '\n', '"']),
        "Choose a simple XDG_CACHE_HOME path for the native libraries"
    );
    Ok(dir)
}

fn unpack(mut exe: fs::File, dest: &Path, digest: &str, size: i64) -> Result<()> {
    // Validate the entire payload before extracting or executing any of it.
    exe.seek(SeekFrom::End(-size))?;
    let mut hash = Sha256::new();
    io::copy(&mut exe, &mut hash)?;
    ensure!(
        format!("{:x}", hash.finalize()) == digest,
        "Incomplete or damaged download"
    );
    let mut archive = zip::ZipArchive::new(exe)?;
    let staging = tempfile::Builder::new()
        .prefix(".unpack-")
        .tempdir_in(dest.parent().unwrap())?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = entry.enclosed_name().context("Unsafe archive path")?;
        ensure!(entry.is_file(), "Unexpected non-file in package");
        let path = staging.path().join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut output = fs::File::create_new(&path)?;
        io::copy(&mut entry, &mut output)?;
        if entry.unix_mode().unwrap_or(0) & 0o111 != 0 {
            output.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
    }
    // GTK caches contain quoted absolute plugin paths. Resolve them only once.
    for rel in [
        "lib/gdk-pixbuf-2.0/2.10.0/loaders.cache",
        "lib/gtk-3.0/3.0.0/immodules.cache",
    ] {
        let path = staging.path().join(rel);
        let data = fs::read_to_string(&path)?;
        let lib = dest.join("lib");
        fs::write(
            path,
            data.replace(
                "@SCRIBE_LIB@",
                lib.to_str().context("Cache path must be UTF-8")?,
            ),
        )?;
    }
    // An atomic rename also handles simultaneous first launches.
    if let Err(error) = fs::rename(staging.path(), dest) {
        if !dest.join("sami-scribe").is_file() {
            return Err(error.into());
        }
    }
    Ok(())
}

// A minimal Linux desktop may have no EGL implementation. Use the private
// software renderer only there, leaving the user's GPU driver in control elsewhere.
fn has_egl_vendor() -> bool {
    env::var_os("__EGL_VENDOR_LIBRARY_FILENAMES").is_some()
        || env::var_os("__EGL_VENDOR_LIBRARY_DIRS").is_some()
        || ["/etc/glvnd/egl_vendor.d", "/usr/share/glvnd/egl_vendor.d"]
            .iter()
            .any(|dir| {
                fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
            })
}

fn main() -> Result<()> {
    let digest = option_env!("SAMI_PAYLOAD_SHA256").context("Launcher built without a payload")?;
    let size = option_env!("SAMI_PAYLOAD_BYTES")
        .context("Missing payload size")?
        .parse::<i64>()?;
    let root = private_cache()?.join(digest);
    let app = root.join("sami-scribe");
    if !app.is_file() {
        unpack(fs::File::open(env::current_exe()?)?, &root, digest, size)
            .context("Could not unpack Sámi Scribe")?;
    }
    let lib = root.join("lib");
    let share = root.join("share");
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mut cmd = Command::new(app);
    // libwebkit's relocated helper path uses /proc/self/cwd. Keep the
    // caller's cwd for CLI mode, where relative input filenames matter.
    if args.first().is_none_or(|s| s != "--transcribe") {
        cmd.current_dir(&root);
    }
    let data = env::var_os("XDG_DATA_DIRS")
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    cmd.args(args)
        .env("SAMI_MODELS", root.join("models"))
        .env("LD_LIBRARY_PATH", &lib)
        .env(
            "XDG_DATA_DIRS",
            env::join_paths(std::iter::once(share.clone()).chain(env::split_paths(&data)))?,
        )
        .env("GSETTINGS_SCHEMA_DIR", share.join("glib-2.0/schemas"))
        .env("GIO_MODULE_DIR", lib.join("gio/modules"))
        .env(
            "GDK_PIXBUF_MODULE_FILE",
            lib.join("gdk-pixbuf-2.0/2.10.0/loaders.cache"),
        )
        .env(
            "GTK_IM_MODULE_FILE",
            lib.join("gtk-3.0/3.0.0/immodules.cache"),
        )
        .env(
            "WEBKIT_INJECTED_BUNDLE_PATH",
            lib.join("webkit2gtk-4.1/injected-bundle"),
        );
    if !has_egl_vendor() {
        let mesa = root.join("mesa");
        cmd.env("LD_LIBRARY_PATH", env::join_paths([&lib, &mesa])?)
            .env("LIBGL_DRIVERS_PATH", mesa.join("dri"))
            .env("__EGL_VENDOR_LIBRARY_FILENAMES", mesa.join("50_mesa.json"))
            .env("LIBGL_ALWAYS_SOFTWARE", "1");
    }
    if !Path::new("/etc/fonts/fonts.conf").exists() {
        cmd.env("FONTCONFIG_FILE", root.join("fonts.conf"));
    }
    if !Path::new("/usr/share/alsa/alsa.conf").exists() {
        cmd.env("ALSA_CONFIG_DIR", share.join("alsa"))
            .env("ALSA_CONFIG_PATH", share.join("alsa/alsa.conf"));
    }
    Err(cmd.exec()).context("Could not start Sámi Scribe. Check that the cache allows execution")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;

    #[test]
    fn verify_before_unpacking_and_relocate_atomically() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let cache = temp.path().join("Sámi Scribe");
        let exe = temp.path().join("app.run");
        let pixbuf = "lib/gdk-pixbuf-2.0/2.10.0/loaders.cache";
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(
            "sami-scribe",
            SimpleFileOptions::default().unix_permissions(0o755),
        )?;
        zip.write_all(b"app")?;
        for file in [pixbuf, "lib/gtk-3.0/3.0.0/immodules.cache"] {
            zip.start_file(file, SimpleFileOptions::default())?;
            zip.write_all(b"@SCRIBE_LIB@/module.so")?;
        }
        let payload = zip.finish()?.into_inner();
        fs::write(&exe, [b"executable prefix".as_slice(), &payload].concat())?;
        let size = payload.len() as i64;
        assert!(unpack(fs::File::open(&exe)?, &cache, "bad checksum", size).is_err());
        assert!(!cache.exists());
        let hash = format!("{:x}", Sha256::digest(&payload));
        for _ in 0..2 {
            unpack(fs::File::open(&exe)?, &cache, &hash, size)?;
            assert_eq!(
                fs::read_to_string(cache.join(pixbuf))?,
                format!("{}/lib/module.so", cache.display())
            );
            assert_ne!(
                fs::metadata(cache.join("sami-scribe"))?
                    .permissions()
                    .mode()
                    & 0o100,
                0
            );
        }
        Ok(())
    }
}
