use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use orbit_local::ffi;
use std::ffi::{c_char, CStr, CString};

fn reply(env: &mut JNIEnv, raw: *mut c_char) -> jstring {
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let text = unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    unsafe { ffi::orbit_free(raw) };
    env.new_string(text).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_io_drypeng_orbit_Core_start(mut env: JNIEnv, _class: JClass, config: JString) -> jstring {
    let Ok(config) = env.get_string(&config).map(String::from) else {
        return std::ptr::null_mut();
    };
    let Ok(config) = CString::new(config) else {
        return std::ptr::null_mut();
    };
    let raw = unsafe { ffi::orbit_start(config.as_ptr()) };
    reply(&mut env, raw)
}

#[no_mangle]
pub extern "system" fn Java_io_drypeng_orbit_Core_resume(mut env: JNIEnv, _class: JClass) -> jstring {
    let raw = ffi::orbit_resume();
    reply(&mut env, raw)
}

#[no_mangle]
pub extern "system" fn Java_io_drypeng_orbit_Core_stop(_env: JNIEnv, _class: JClass) {
    ffi::orbit_stop();
}
