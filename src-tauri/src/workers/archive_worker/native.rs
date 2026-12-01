use super::{Filter, Format};
use std::{
    ffi::{CStr, CString},
    os::{
        fd::RawFd,
        raw::{c_char, c_int, c_void},
    },
    ptr::NonNull,
};

pub enum Archive {}
pub enum Entry {}

// Link the Linux runtime SONAME directly so development headers are unnecessary.
#[link(name = "libarchive.so.13", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn archive_error_string(a: *mut Archive) -> *const c_char;
    fn archive_read_new() -> *mut Archive;
    fn archive_read_free(a: *mut Archive) -> c_int;
    fn archive_read_support_format_zip(a: *mut Archive) -> c_int;
    fn archive_read_support_format_tar(a: *mut Archive) -> c_int;
    fn archive_read_support_format_7zip(a: *mut Archive) -> c_int;
    fn archive_read_support_format_raw(a: *mut Archive) -> c_int;
    fn archive_read_support_format_empty(a: *mut Archive) -> c_int;
    fn archive_read_support_filter_gzip(a: *mut Archive) -> c_int;
    fn archive_read_support_filter_xz(a: *mut Archive) -> c_int;
    fn archive_read_support_filter_bzip2(a: *mut Archive) -> c_int;
    fn archive_read_open_fd(a: *mut Archive, fd: c_int, block_size: usize) -> c_int;
    fn archive_read_next_header(a: *mut Archive, entry: *mut *mut Entry) -> c_int;
    fn archive_read_data(a: *mut Archive, data: *mut c_void, size: usize) -> isize;
    fn archive_read_close(a: *mut Archive) -> c_int;
    fn archive_filter_bytes(a: *mut Archive, index: c_int) -> i64;
    fn archive_filter_count(a: *mut Archive) -> c_int;
    fn archive_filter_name(a: *mut Archive, index: c_int) -> *const c_char;
    fn archive_write_new() -> *mut Archive;
    fn archive_write_free(a: *mut Archive) -> c_int;
    fn archive_write_set_format_zip(a: *mut Archive) -> c_int;
    fn archive_write_set_format_pax_restricted(a: *mut Archive) -> c_int;
    fn archive_write_add_filter_gzip(a: *mut Archive) -> c_int;
    fn archive_write_add_filter_xz(a: *mut Archive) -> c_int;
    fn archive_write_open_fd(a: *mut Archive, fd: c_int) -> c_int;
    fn archive_write_header(a: *mut Archive, entry: *mut Entry) -> c_int;
    fn archive_write_data(a: *mut Archive, data: *const c_void, size: usize) -> isize;
    fn archive_write_finish_entry(a: *mut Archive) -> c_int;
    fn archive_write_close(a: *mut Archive) -> c_int;
    fn archive_entry_new() -> *mut Entry;
    fn archive_entry_free(entry: *mut Entry);
    fn archive_entry_set_pathname_utf8(entry: *mut Entry, path: *const c_char);
    fn archive_entry_set_mode(entry: *mut Entry, mode: libc::mode_t);
    fn archive_entry_set_size(entry: *mut Entry, size: i64);
    fn archive_entry_set_mtime(entry: *mut Entry, seconds: libc::time_t, nanos: libc::c_long);
    fn archive_entry_pathname_utf8(entry: *mut Entry) -> *const c_char;
    fn archive_entry_size(entry: *mut Entry) -> i64;
    fn archive_entry_size_is_set(entry: *mut Entry) -> c_int;
    fn archive_entry_filetype(entry: *mut Entry) -> libc::mode_t;
    fn archive_entry_hardlink(entry: *mut Entry) -> *const c_char;
    fn archive_entry_symlink(entry: *mut Entry) -> *const c_char;
    fn archive_entry_is_encrypted(entry: *mut Entry) -> c_int;
}

pub struct Member {
    pub name: String,
    pub kind: libc::mode_t,
    pub size: Option<u64>,
}

pub struct Handle(NonNull<Archive>, bool);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            if self.1 {
                archive_write_free(self.0.as_ptr());
            } else {
                archive_read_free(self.0.as_ptr());
            }
        }
    }
}
impl Handle {
    fn ptr(&self) -> *mut Archive {
        self.0.as_ptr()
    }
    fn error(&self) -> String {
        unsafe {
            let error = archive_error_string(self.ptr());
            if error.is_null() {
                "libarchive operation failed".into()
            } else {
                CStr::from_ptr(error).to_string_lossy().into_owned()
            }
        }
    }
    fn check(&self, status: c_int) -> Result<(), String> {
        // Warnings can signal incomplete output or fallback to an external codec.
        if status == 0 {
            Ok(())
        } else {
            Err(self.error())
        }
    }
    pub fn reader(fd: RawFd, format: Format, filter: Filter) -> Result<Self, String> {
        unsafe {
            let handle = Self(
                NonNull::new(archive_read_new()).ok_or("Cannot allocate archive reader")?,
                false,
            );
            let a = handle.ptr();
            handle.check(match format {
                Format::Zip => archive_read_support_format_zip(a),
                Format::Tar => archive_read_support_format_tar(a),
                Format::SevenZip => archive_read_support_format_7zip(a),
                Format::Raw => archive_read_support_format_raw(a),
            })?;
            if matches!(format, Format::Raw) {
                handle.check(archive_read_support_format_empty(a))?;
            }
            match filter {
                Filter::None => (),
                Filter::Gzip => handle.check(archive_read_support_filter_gzip(a))?,
                Filter::Xz => handle.check(archive_read_support_filter_xz(a))?,
                Filter::Bzip2 => handle.check(archive_read_support_filter_bzip2(a))?,
            }
            handle.check(archive_read_open_fd(a, fd, 64 * 1024))?;
            let expected = match filter {
                Filter::None => c"none",
                Filter::Gzip => c"gzip",
                Filter::Xz => c"xz",
                Filter::Bzip2 => c"bzip2",
            };
            let name = archive_filter_name(a, 0);
            if name.is_null()
                || CStr::from_ptr(name) != expected
                || archive_filter_count(a) != if filter == Filter::None { 1 } else { 2 }
            {
                return Err("Archive compression does not match its filename".into());
            }
            Ok(handle)
        }
    }
    pub fn writer(fd: RawFd, format: Format, filter: Filter) -> Result<Self, String> {
        unsafe {
            let handle = Self(
                NonNull::new(archive_write_new()).ok_or("Cannot allocate archive writer")?,
                true,
            );
            let a = handle.ptr();
            handle.check(match format {
                Format::Zip => archive_write_set_format_zip(a),
                Format::Tar => archive_write_set_format_pax_restricted(a),
                _ => return Err("Unsupported archive creation format".into()),
            })?;
            match filter {
                Filter::None => (),
                Filter::Gzip => handle.check(archive_write_add_filter_gzip(a))?,
                Filter::Xz => handle.check(archive_write_add_filter_xz(a))?,
                Filter::Bzip2 => return Err("Unsupported archive creation filter".into()),
            }
            handle.check(archive_write_open_fd(a, fd))?;
            Ok(handle)
        }
    }
    pub fn next(&mut self) -> Result<Option<Member>, String> {
        unsafe {
            let mut entry = std::ptr::null_mut();
            let status = archive_read_next_header(self.ptr(), &mut entry);
            if status == 1 {
                return Ok(None);
            }
            self.check(status)?;
            if archive_entry_is_encrypted(entry) != 0 {
                return Err("Encrypted archives are unsupported".into());
            }
            if !archive_entry_hardlink(entry).is_null() || !archive_entry_symlink(entry).is_null() {
                return Err("Archive links are unsupported".into());
            }
            let name = archive_entry_pathname_utf8(entry);
            if name.is_null() {
                return Err("Archive entry name is unavailable as UTF-8".into());
            }
            let size = if archive_entry_size_is_set(entry) != 0 {
                Some(
                    u64::try_from(archive_entry_size(entry))
                        .map_err(|_| "Invalid archive entry size")?,
                )
            } else {
                None
            };
            Ok(Some(Member {
                name: CStr::from_ptr(name)
                    .to_str()
                    .map_err(|e| e.to_string())?
                    .to_owned(),
                kind: archive_entry_filetype(entry),
                size,
            }))
        }
    }
    pub fn input_bytes(&self) -> u64 {
        unsafe { archive_filter_bytes(self.ptr(), -1).max(0) as u64 }
    }
    pub fn read(&mut self, bytes: &mut [u8]) -> Result<usize, String> {
        let count =
            unsafe { archive_read_data(self.ptr(), bytes.as_mut_ptr().cast(), bytes.len()) };
        usize::try_from(count).map_err(|_| self.error())
    }
    pub fn header(
        &mut self,
        name: &str,
        mode: libc::mode_t,
        size: u64,
        mtime: i64,
    ) -> Result<(), String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        unsafe {
            let entry = NonNull::new(archive_entry_new())
                .ok_or("Cannot allocate archive entry")?
                .as_ptr();
            archive_entry_set_pathname_utf8(entry, name.as_ptr());
            archive_entry_set_mode(entry, mode);
            archive_entry_set_size(entry, i64::try_from(size).unwrap_or(i64::MAX));
            archive_entry_set_mtime(entry, mtime as libc::time_t, 0);
            let status = archive_write_header(self.ptr(), entry);
            archive_entry_free(entry);
            self.check(status)
        }
    }
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let count = unsafe { archive_write_data(self.ptr(), bytes.as_ptr().cast(), bytes.len()) };
        if count == bytes.len() as isize {
            Ok(())
        } else {
            Err(self.error())
        }
    }
    pub fn finish_entry(&mut self) -> Result<(), String> {
        self.check(unsafe { archive_write_finish_entry(self.ptr()) })
    }
    pub fn close(self) -> Result<(), String> {
        self.check(unsafe {
            if self.1 {
                archive_write_close(self.ptr())
            } else {
                archive_read_close(self.ptr())
            }
        })
    }
}

// libarchive uses the calling thread's locale for pathname conversions.
pub struct Utf8Locale {
    locale: libc::locale_t,
    previous: libc::locale_t,
}

impl Utf8Locale {
    pub fn enter() -> Result<Self, String> {
        unsafe {
            let locale = libc::newlocale(
                libc::LC_CTYPE_MASK,
                c"C.UTF-8".as_ptr(),
                std::ptr::null_mut(),
            );
            if locale.is_null() {
                return Err("C.UTF-8 locale is unavailable".into());
            }
            let previous = libc::uselocale(locale);
            if previous.is_null() {
                libc::freelocale(locale);
                return Err("Cannot select UTF-8 for archive paths".into());
            }
            Ok(Self { locale, previous })
        }
    }
}

impl Drop for Utf8Locale {
    fn drop(&mut self) {
        unsafe {
            libc::uselocale(self.previous);
            libc::freelocale(self.locale);
        }
    }
}
