use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn answer(res: Result<u16, String>) -> *mut c_char {
    let text = match res {
        Ok(port) => serde_json::json!({ "port": port }),
        Err(e) => serde_json::json!({ "error": e }),
    };
    CString::new(text.to_string()).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

fn guarded(work: impl FnOnce() -> Result<u16, String>) -> Result<u16, String> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("the core failed".into()))
}

/// # Safety
/// `config_json` is null or points to a NUL-terminated string that stays valid during the call.
#[no_mangle]
pub unsafe extern "C" fn orbit_start(config_json: *const c_char) -> *mut c_char {
    answer(guarded(|| {
        if config_json.is_null() {
            return Err("no configuration".into());
        }
        let text = unsafe { CStr::from_ptr(config_json) }.to_str().map_err(|_| "the configuration is not UTF-8".to_string())?;
        crate::start(crate::Config::parse(text)?)
    }))
}

/// # Safety
/// `text` is null or a pointer returned by `orbit_start` or `orbit_resume` that was not freed before.
#[no_mangle]
pub unsafe extern "C" fn orbit_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

#[no_mangle]
pub extern "C" fn orbit_stop() {
    let _ = catch_unwind(crate::stop);
}

#[no_mangle]
pub extern "C" fn orbit_resume() -> *mut c_char {
    answer(guarded(crate::resume))
}
