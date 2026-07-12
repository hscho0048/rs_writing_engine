use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

#[repr(C)]
pub struct FfiBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub capacity: usize,
}

impl FfiBytes {
    pub(super) fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            capacity: 0,
        }
    }
}

/// Run `f`, converting any panic into a JSON error string so it never unwinds
/// across the C FFI boundary (which is undefined behavior / process abort).
pub(super) fn guard_string(f: impl FnOnce() -> *mut c_char) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| string_to_c(error_json("internal panic")))
}

/// Panic-safe variant returning empty bytes on panic.
pub(super) fn guard_bytes(f: impl FnOnce() -> FfiBytes) -> FfiBytes {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| FfiBytes::empty())
}

/// Panic-safe variant returning a null pointer on panic.
pub(super) fn guard_ptr<T>(f: impl FnOnce() -> *mut T) -> *mut T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(ptr::null_mut())
}

pub(super) unsafe fn read_optional_c_string(value: *const c_char) -> Option<String> {
    if value.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(value) }
        .to_str()
        .ok()
        .map(ToOwned::to_owned)
}

pub(super) fn result_string_to_c(result: Result<String, String>) -> *mut c_char {
    match result {
        Ok(value) => string_to_c(value),
        Err(error) => string_to_c(error_json(&error)),
    }
}

pub(super) fn string_to_c(value: String) -> *mut c_char {
    let sanitized = value.replace('\0', "\\u0000");
    CString::new(sanitized)
        .expect("sanitized string has no null bytes")
        .into_raw()
}

pub(super) fn error_json(message: &str) -> String {
    let escaped = serde_json::to_string(message).expect("serializing a string cannot fail");
    format!("{{\"error\":{escaped}}}")
}

pub(super) fn vec_to_ffi_bytes(mut bytes: Vec<u8>) -> FfiBytes {
    let result = FfiBytes {
        ptr: bytes.as_mut_ptr(),
        len: bytes.len(),
        capacity: bytes.capacity(),
    };
    std::mem::forget(bytes);
    result
}
