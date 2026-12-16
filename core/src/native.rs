use crate::{DiarUpdate, Recognition};
use anyhow::{anyhow, Context, Result};
use serde::de::DeserializeOwned;
use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::Path,
    ptr,
};

extern "C" {
    fn ss_open(asr: *const c_char, diar: *const c_char, threads: c_int) -> *mut c_void;
    fn ss_close(ctx: *mut c_void);
    fn ss_error() -> *const c_char;
    fn ss_transcribe(ctx: *mut c_void, pcm: *const f32, count: c_int) -> *const c_char;
    fn ss_reset_diar(ctx: *mut c_void, live: c_int) -> c_int;
    fn ss_diarize(ctx: *mut c_void, pcm: *const f32, count: c_int, last: c_int) -> *const c_char;
}

pub struct Native(*mut c_void);
impl Drop for Native {
    fn drop(&mut self) {
        unsafe { ss_close(self.0) }
    }
}
fn error() -> anyhow::Error {
    anyhow!(
        "{}",
        unsafe { CStr::from_ptr(ss_error()) }.to_string_lossy()
    )
}
fn parse<T: DeserializeOwned>(s: *const c_char) -> Result<T> {
    if s.is_null() {
        return Err(error());
    }
    // bridge.h keeps the returned buffer valid until the next inference call.
    serde_json::from_slice(unsafe { CStr::from_ptr(s) }.to_bytes())
        .context("Invalid inference response")
}
fn path(p: &Path) -> Result<CString> {
    anyhow::ensure!(
        p.is_file(),
        "Model file not found at {}. Run scripts/setup.py or reinstall the app.",
        p.display()
    );
    Ok(CString::new(
        p.to_str().context("Model path must be UTF-8")?,
    )?)
}
impl Native {
    pub fn new(asr: &Path, diar: Option<&Path>, live: bool) -> Result<Self> {
        let asr = path(asr)?;
        let diar = diar.map(path).transpose()?;
        let threads = std::thread::available_parallelism().map_or(4, |p| p.get().min(6)) as i32;
        let ctx = unsafe {
            ss_open(
                asr.as_ptr(),
                diar.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
                threads,
            )
        };
        if ctx.is_null() {
            return Err(error());
        }
        let engine = Self(ctx);
        if diar.is_some() && unsafe { ss_reset_diar(ctx, live as i32) } != 0 {
            return Err(error());
        }
        Ok(engine)
    }
    pub fn transcribe(&mut self, pcm: &[f32]) -> Result<Recognition> {
        parse(unsafe { ss_transcribe(self.0, pcm.as_ptr(), pcm.len() as i32) })
    }
    pub fn diarize(&mut self, pcm: &[f32], last: bool) -> Result<DiarUpdate> {
        parse(unsafe { ss_diarize(self.0, pcm.as_ptr(), pcm.len() as i32, last as i32) })
    }
}
