//! Functions the compiler calls by itself. Usually the C library brings them.
//! Written in assembly, because the compiler would turn loops into calls of
//! exactly these functions.

use core::{arch::asm, ffi::c_void};

#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(
    target: *mut c_void,
    source: *const c_void,
    bytes: usize,
) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        asm!(
            "rep movsb",
            inout("rcx") bytes => _, inout("rdi") target => _, inout("rsi") source => _,
            options(nostack, preserves_flags)
        );
    }
    target
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memmove(
    target: *mut c_void,
    source: *const c_void,
    bytes: usize,
) -> *mut c_void {
    if (target as usize).wrapping_sub(source as usize) >= bytes {
        // SAFETY: Copying upwards never reads a byte that was already written.
        return unsafe { memcpy(target, source, bytes) };
    }
    // SAFETY: Guaranteed by the caller. The end is copied first.
    unsafe {
        asm!(
            "std",
            "rep movsb",
            "cld",
            inout("rcx") bytes => _,
            inout("rdi") target.wrapping_byte_add(bytes).wrapping_byte_sub(1) => _,
            inout("rsi") source.wrapping_byte_add(bytes).wrapping_byte_sub(1) => _,
            options(nostack)
        );
    }
    target
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memset(target: *mut c_void, value: i32, bytes: usize) -> *mut c_void {
    // SAFETY: Guaranteed by the caller.
    unsafe {
        asm!(
            "rep stosb",
            inout("rcx") bytes => _, inout("rdi") target => _, in("al") value as u8,
            options(nostack, preserves_flags)
        );
    }
    target
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(first: *const c_void, second: *const c_void, bytes: usize) -> i32 {
    for index in 0..bytes {
        // SAFETY: Guaranteed by the caller. Volatile keeps the loop a loop.
        let (a, b) = unsafe {
            (
                first.cast::<u8>().add(index).read_volatile(),
                second.cast::<u8>().add(index).read_volatile(),
            )
        };
        if a != b {
            return i32::from(a) - i32::from(b);
        }
    }
    0
}

#[unsafe(no_mangle)]
unsafe extern "C" fn bcmp(first: *const c_void, second: *const c_void, bytes: usize) -> i32 {
    // SAFETY: Guaranteed by the caller.
    unsafe { memcmp(first, second, bytes) }
}

/// The precompiled standard library refers to these, but an error ends a cell
/// without unwinding.
#[unsafe(no_mangle)]
extern "C" fn rust_eh_personality() {}

#[unsafe(no_mangle)]
extern "C" fn _Unwind_Resume() -> ! {
    crate::exit(103)
}
