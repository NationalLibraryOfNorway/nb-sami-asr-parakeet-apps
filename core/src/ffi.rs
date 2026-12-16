//! Ownership contract in include/sami.h. Never unwind into Swift or JNI.
use super::Session;
use anyhow::{ensure, Result};
use std::{
    cell::RefCell,
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
};

struct Handle {
    session: Session,
    reply: CString,
}
thread_local! { static ERROR:RefCell<CString> = RefCell::default(); }
fn boundary<T: Default>(run: impl FnOnce() -> Result<T>) -> T {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
        Ok(Ok(reply)) => reply,
        e => {
            let reason = match e {
                Ok(Err(e)) => format!("{e:#}"),
                _ => "Transcription engine failed".into(),
            };
            ERROR.with(|s| *s.borrow_mut() = CString::new(reason.replace('\0', " ")).unwrap());
            T::default()
        }
    }
}
#[no_mangle]
pub extern "C" fn sami_error() -> *const c_char {
    ERROR.with(|s| s.borrow().as_ptr())
}
#[no_mangle]
pub unsafe extern "C" fn sami_open(
    asr: *const c_char,
    diar: *const c_char,
    live: i32,
) -> *mut c_void {
    boundary(|| {
        ensure!(!asr.is_null(), "Missing ASR model path");
        let asr = Path::new(CStr::from_ptr(asr).to_str()?);
        let diar = if diar.is_null() {
            None
        } else {
            Some(Path::new(CStr::from_ptr(diar).to_str()?))
        };
        let session = Session::open(asr, diar, live != 0)?;
        Ok(Box::into_raw(Box::new(Handle {
            session,
            reply: CString::default(),
        }))
        .cast())
    })
}
#[no_mangle]
pub unsafe extern "C" fn sami_feed(
    handle: *mut c_void,
    pcm: *const f32,
    count: i32,
    rate: i32,
    finish: i32,
) -> *const c_char {
    boundary(|| {
        let h = handle
            .cast::<Handle>()
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Missing session"))?;
        ensure!(
            (8000..=384000).contains(&rate) && (0..=rate * 30).contains(&count),
            "Invalid sample count or rate"
        );
        ensure!(count == 0 || !pcm.is_null(), "Missing PCM buffer");
        let samples = if count == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(pcm, count as usize)
        };
        h.reply = match h.session.feed(samples, rate as usize, finish != 0)? {
            Some(t) => CString::new(serde_json::to_vec(&t)?)?,
            None => CString::new("{}")?,
        };
        Ok(h.reply.as_ptr())
    })
}
#[no_mangle]
pub unsafe extern "C" fn sami_close(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<Handle>()))
    }
}

#[test]
fn rejects_null_paths() {
    unsafe {
        assert!(sami_open(std::ptr::null(), std::ptr::null(), 0).is_null());
        assert!(!CStr::from_ptr(sami_error()).is_empty());
        sami_close(std::ptr::null_mut());
    }
}
