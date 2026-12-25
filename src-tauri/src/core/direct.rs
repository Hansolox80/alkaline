//! Files read and written straight on the drive, without the copy that Windows keeps in the free RAM.

use super::win::{wide, Handle};
use super::{ApiError, Res};
use crate::i18n::msg;
use std::alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout};
use std::path::Path;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::OVERLAPPED;

pub const PAGE: usize = 4096;

/// Memory aligned to a page.
pub struct Buf {
    p: *mut u8,
    len: usize,
}

unsafe impl Send for Buf {}
unsafe impl Sync for Buf {}

impl Buf {
    pub fn new(len: usize) -> Self {
        let l = Self::layout(len);
        let p = unsafe { alloc_zeroed(l) };
        if p.is_null() {
            handle_alloc_error(l);
        }
        Self { p, len }
    }
    fn layout(len: usize) -> Layout {
        Layout::from_size_align(len.max(PAGE), PAGE).expect("valid size")
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn ptr(&self) -> *mut u8 {
        self.p
    }
    pub fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.p, self.len) }
    }
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.p, self.len) }
    }
}

impl Drop for Buf {
    fn drop(&mut self) {
        unsafe { dealloc(self.p, Self::layout(self.len)) };
    }
}

/// Opens a file straight on the drive. Addresses, positions and sizes must be multiples of 4 KB.
pub fn open_raw(path: &Path, write: bool, overlapped: bool) -> Res<Handle> {
    let name = wide(&path.to_string_lossy());
    let (access, create) =
        if write { (GENERIC_READ.0 | GENERIC_WRITE.0, CREATE_ALWAYS) } else { (GENERIC_READ.0, OPEN_EXISTING) };
    let mut flags = FILE_FLAG_NO_BUFFERING;
    if write {
        flags |= FILE_FLAG_WRITE_THROUGH;
    }
    if overlapped {
        // If the app is forced to close, Windows deletes the file.
        flags |= FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE;
    }
    let h = unsafe {
        CreateFileW(PCWSTR(name.as_ptr()), access, FILE_SHARE_READ | FILE_SHARE_DELETE, None, create, flags, None)
    };
    Ok(Handle(h.map_err(|e| ApiError::from(e).context(msg::disk_not_opened()))?))
}

/// The way Windows receives a position.
pub fn at(offset: u64) -> OVERLAPPED {
    let mut ov = OVERLAPPED::default();
    ov.Anonymous.Anonymous.Offset = offset as u32;
    ov.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
    ov
}

/// Synchronous read at a position, for files opened without `overlapped`.
pub fn read_at(h: &Handle, offset: u64, out: &mut [u8]) -> Res<usize> {
    let (mut n, mut ov) = (0, at(offset));
    unsafe { ReadFile(h.0, Some(out), Some(&mut n), Some(&mut ov)) }
        .map_err(|e| ApiError::from(e).context(msg::disk_not_read()))?;
    Ok(n as usize)
}
