//! WebAssembly exports: a byte buffer in, a byte buffer out. The host
//! allocates the request with `dimmer_alloc`, calls `dimmer_check`, reads the
//! response at the returned pointer and length, then frees both buffers.
//! No imports are needed: the module runs with an empty import object.
use std::alloc::{alloc, dealloc, Layout};

fn layout(len: usize) -> Option<Layout> {
    Layout::from_size_align(len.max(1), 1).ok()
}

#[no_mangle]
pub extern "C" fn dimmer_alloc(len: usize) -> *mut u8 {
    match layout(len) {
        // SAFETY: the layout has a nonzero size.
        Some(l) => unsafe { alloc(l) },
        None => std::ptr::null_mut(),
    }
}

/// # Safety
/// `ptr` must come from `dimmer_alloc(len)` and not be freed twice.
#[no_mangle]
pub unsafe extern "C" fn dimmer_free(ptr: *mut u8, len: usize) {
    if let (false, Some(l)) = (ptr.is_null(), layout(len)) {
        dealloc(ptr, l);
    }
}

/// Returns the response as `(pointer << 32) | length`, allocated with
/// `dimmer_alloc`; the host frees it with `dimmer_free`.
///
/// # Safety
/// `ptr..ptr+len` must be a live buffer written by the host.
#[no_mangle]
pub unsafe extern "C" fn dimmer_check(ptr: *const u8, len: usize) -> u64 {
    let bytes = std::slice::from_raw_parts(ptr, len);
    let response = match std::str::from_utf8(bytes) {
        Ok(text) => crate::handle(text),
        Err(_) => {
            r#"{"protocol":1,"error":{"code":"invalid_request","detail":"request is not UTF-8"}}"#
                .into()
        }
    };
    let out = response.into_bytes().into_boxed_slice();
    let n = out.len();
    let p = Box::into_raw(out) as *mut u8;
    ((p as u64) << 32) | n as u64
}
