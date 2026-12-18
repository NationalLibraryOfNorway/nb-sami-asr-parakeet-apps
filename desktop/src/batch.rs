//! Keep native file identities out of the webview. Reordering and previewing
//! operate on positions, including when multiple files have the same name.
use crate::JobFailure;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

fn name(path: &Path) -> Cow<'_, str> {
    path.file_name().unwrap_or_default().to_string_lossy()
}

#[derive(Default)]
pub(super) struct Queue {
    selection: Vec<PathBuf>,
    index: usize,
    pending: Option<(Vec<PathBuf>, bool)>,
}

impl Queue {
    pub fn paths(&self) -> &[PathBuf] {
        &self.selection
    }

    pub fn offer(&mut self, paths: Vec<PathBuf>, add: bool) -> Result<Value> {
        ensure!(self.pending.is_none(), "File selection already in progress");
        ensure!(!paths.is_empty(), "No audio files selected");
        for path in &paths {
            ensure!(path.is_file(), "Cannot open audio file {}", name(path));
        }
        let add = add && !self.selection.is_empty();
        self.pending = Some((paths, add));
        Ok(json!({"event":"offerFile","add":add}))
    }

    // Do not change the existing preview or its transcript until the user
    // accepts the replacement. Return only newly imported paths for history.
    pub fn accept(&mut self, accept: bool) -> Option<(bool, &[PathBuf])> {
        let (paths, add) = self.pending.take().filter(|_| accept)?;
        if !add {
            self.selection.clear();
        }
        self.index = self.selection.len();
        self.selection.extend(paths);
        Some((add, &self.selection[self.index..]))
    }

    pub fn arrange(&mut self, order: &[usize]) -> Result<()> {
        ensure!(
            !order.is_empty() && order.len() <= self.selection.len(),
            "Invalid file order"
        );
        let mut seen = vec![false; self.selection.len()];
        let mut next = Vec::with_capacity(order.len());
        for &i in order {
            ensure!(i < seen.len() && !seen[i], "Invalid file order");
            seen[i] = true;
            next.push(self.selection[i].clone());
        }
        self.index = order
            .iter()
            .position(|&i| i == self.index)
            .unwrap_or_else(|| self.index.min(next.len() - 1));
        self.selection = next;
        Ok(())
    }

    pub fn focus(&mut self, index: usize) -> Result<&Path> {
        let path = self.selection.get(index).context("Unknown audio file")?;
        self.index = index;
        Ok(path)
    }

    pub fn current(&self) -> &Path {
        &self.selection[self.index]
    }

    pub fn file_event(&self, source: u64, add: bool) -> Value {
        let files: Vec<_> = self
            .selection
            .iter()
            .map(|path| json!({"name":name(path),"size":path.metadata().map_or(0, |m| m.len())}))
            .collect();
        let current = &files[self.index];
        json!({"event":"file","source":source,"name":current["name"],"size":current["size"],
            "files":files,"index":self.index,"add":add})
    }

    pub fn check_destination(&self, path: &Path) -> Result<()> {
        let dest = path.exists().then(|| path.canonicalize()).transpose()?;
        for audio in &self.selection {
            let alias = dest
                .as_ref()
                .is_some_and(|target| audio.canonicalize().ok().as_ref() == Some(target));
            ensure!(
                audio != path && !alias,
                "Choose a destination other than the audio source"
            );
        }
        Ok(())
    }
}

// Each invocation of transcribe owns a fresh model session. File times stay
// local here so the UI can offer both independent and continuous timelines.
pub(super) fn run(
    paths: &[PathBuf],
    stop: &AtomicBool,
    mut transcribe: impl FnMut(&Path) -> Result<Option<f64>, JobFailure>,
    mut emit: impl FnMut(Value),
) -> Result<(), JobFailure> {
    let batch = paths.len() > 1;
    for (index, path) in paths.iter().enumerate() {
        if stop.load(Ordering::Acquire) {
            break;
        }
        if batch {
            emit(json!({"event":"fileStart","index":index}));
        }
        if stop.load(Ordering::Acquire) {
            break;
        }
        let Some(duration) = transcribe(path).map_err(|mut failure| {
            failure.detail = format!("{}: {}", name(path), failure.detail);
            failure
        })?
        else {
            break;
        };
        if batch && !stop.load(Ordering::Acquire) {
            emit(json!({"event":"fileEnd","index":index,"duration":duration}));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn imports_are_atomic_and_never_expose_paths() -> Result<()> {
        let root = tempfile::tempdir()?;
        let a = root.path().join("one.wav");
        let b = root.path().join("cd1").join("Álgu.wav");
        let c = root.path().join("cd2").join("Álgu.wav");
        for (i, path) in [&a, &b, &c].into_iter().enumerate() {
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, vec![0; i + 1])?;
        }
        let mut files = Queue::default();
        assert_eq!(
            files.offer(vec![a.clone()], true)?,
            json!({"event":"offerFile","add":false})
        );
        let (add, _) = files.accept(true).unwrap();
        assert_eq!(
            files.file_event(1, add),
            json!({
                "event":"file","files":[{"name":"one.wav","size":1}],
                "name":"one.wav","size":1,"index":0,"source":1,"add":false
            })
        );
        assert!(files
            .offer(vec![b.clone(), root.path().to_owned()], true)
            .is_err());
        assert_eq!(files.paths(), std::slice::from_ref(&a));
        files.offer(vec![c.clone()], false)?;
        assert!(files.accept(false).is_none());
        assert_eq!(files.current(), a);
        assert_eq!(files.offer(vec![b.clone(), c.clone()], true)?["add"], true);
        let (add, imported) = files.accept(true).unwrap();
        assert!(add);
        assert_eq!(imported, [b.clone(), c.clone()]);
        assert_eq!(files.current(), b);
        assert_eq!(
            files.file_event(2, add),
            json!({
                "event":"file","files":[{"name":"one.wav","size":1},{"name":"Álgu.wav","size":2},{"name":"Álgu.wav","size":3}],
                "name":"Álgu.wav","size":2,"index":1,"source":2,"add":true
            })
        );
        // A replacement discards all prior paths only after acceptance.
        files.offer(vec![c.clone()], false)?;
        assert_eq!(files.paths().len(), 3);
        files.accept(true).unwrap();
        assert_eq!(files.paths(), [c]);
        Ok(())
    }

    #[test]
    fn reorder_and_remove_follow_the_preview_and_reject_invalid_subsets() -> Result<()> {
        let mut queue = Queue {
            selection: vec!["a.wav".into(), "b.wav".into(), "c.wav".into()],
            ..Default::default()
        };
        queue.focus(2)?;
        for invalid in [&[][..], &[1, 1], &[0, 3], &[usize::MAX]] {
            let old = queue.paths().to_vec();
            assert!(queue.arrange(invalid).is_err());
            assert_eq!(queue.paths(), old);
        }
        assert!(queue.focus(3).is_err());
        assert_eq!(queue.current(), Path::new("c.wav"));
        queue.arrange(&[1, 2, 0])?;
        assert_eq!((queue.index, queue.current()), (1, Path::new("c.wav")));
        queue.arrange(&[2, 0])?;
        assert_eq!((queue.index, queue.current()), (1, Path::new("b.wav")));
        queue.arrange(&[0])?;
        assert_eq!((queue.index, queue.current()), (0, Path::new("a.wav")));
        Ok(())
    }

    #[test]
    fn all_inputs_are_protected_from_overwrite() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = [dir.path().join("a.wav"), dir.path().join("b.wav")];
        for p in &paths {
            fs::write(p, b"input")?;
        }
        let mut queue = Queue::default();
        queue.offer(paths.to_vec(), false)?;
        queue.accept(true).unwrap();
        for path in &paths {
            assert!(queue.check_destination(path).is_err());
        }
        #[cfg(unix)]
        {
            let alias = dir.path().join("alias.txt");
            std::os::unix::fs::symlink(&paths[1], &alias)?;
            assert!(queue.check_destination(&alias).is_err());
        }
        queue.check_destination(&dir.path().join("output.txt"))?;
        Ok(())
    }

    #[test]
    fn ordered_events_only_for_batches() {
        let paths: [PathBuf; 2] = ["z.wav".into(), "a.wav".into()];
        let stop = AtomicBool::new(false);
        let mut events = Vec::new();
        let mut called = Vec::new();
        run(
            &paths,
            &stop,
            |path| {
                called.push(path.to_owned());
                Ok(Some(if called.len() == 1 { 2.5 } else { 1.0 }))
            },
            |e| events.push(e),
        )
        .unwrap();
        assert_eq!(called, paths);
        assert_eq!(
            events,
            [
                json!({"event":"fileStart","index":0}),
                json!({"event":"fileEnd","index":0,"duration":2.5}),
                json!({"event":"fileStart","index":1}),
                json!({"event":"fileEnd","index":1,"duration":1.0}),
            ]
        );
        run(
            &paths[..1],
            &stop,
            |_| Ok(Some(2.5)),
            |_| panic!("unexpected batch event"),
        )
        .unwrap();
    }

    #[test]
    fn stop_during_or_between_files_does_not_start_another_job() {
        let paths: [PathBuf; 2] = ["one.wav".into(), "two.wav".into()];
        for during in [true, false] {
            let stop = AtomicBool::new(false);
            let mut events = Vec::new();
            run(
                &paths,
                &stop,
                |path| {
                    assert_eq!(path, paths[0]);
                    if during {
                        stop.store(true, Ordering::Release);
                    }
                    Ok(Some(1.0))
                },
                |e| {
                    if e["event"] == "fileEnd" {
                        stop.store(true, Ordering::Release);
                    }
                    events.push(e);
                },
            )
            .unwrap();
            assert_eq!(events.len(), if during { 1 } else { 2 });
            assert_eq!(events[0]["event"], "fileStart");
        }
    }

    #[test]
    fn decoder_error_reports_filename_and_ends_the_batch() {
        let paths: [PathBuf; 3] = ["ok.wav".into(), "dir/failed.wav".into(), "never.wav".into()];
        let mut events = Vec::new();
        let error = run(
            &paths,
            &AtomicBool::new(false),
            |path| {
                if path == paths[0] {
                    return Ok(Some(2.5));
                }
                assert_eq!(path, paths[1]);
                Err(JobFailure {
                    key: "fileError",
                    detail: "bad packet".to_owned(),
                })
            },
            |e| events.push(e),
        )
        .unwrap_err();
        assert_eq!(error.key, "fileError");
        assert_eq!(error.detail, "failed.wav: bad packet");
        assert_eq!(events.len(), 3);
        assert_eq!(events[2], json!({"event":"fileStart","index":1}));
    }
}
