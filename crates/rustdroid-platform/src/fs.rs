//! Cross-platform filesystem helpers used by managed storage.
//!
//! This module is the only place in `rustdroid-platform` that performs
//! filesystem locking and free-space queries. Operating-system code is
//! isolated behind `cfg` blocks with narrow `allow(unsafe_code)` attributes.

use std::fs::File;
use std::io;
use std::path::Path;

/// Reports the number of bytes available to the current user on the
/// filesystem that contains `path`.
///
/// # Errors
///
/// Returns an I/O error when the platform query fails or the platform is
/// unsupported.
#[allow(unsafe_code)]
pub fn available_bytes(path: &Path) -> io::Result<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free_bytes_available: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free_bytes: u64 = 0;
        // SAFETY: `wide` is a null-terminated UTF-16 string. The three
        // output pointers point to valid `u64` storage for the duration of
        // the call.
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_bytes_available,
                &mut total_bytes,
                &mut total_free_bytes,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let _ = total_bytes;
        let _ = total_free_bytes;
        Ok(free_bytes_available)
    }

    #[cfg(unix)]
    {
        use std::ffi::CString;

        let bytes = path.as_os_str().as_bytes();
        let c_path = CString::new(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains a NUL byte"))?;
        // SAFETY: `statvfs` writes to the provided `statvfs` value and reads
        // only the null-terminated path string.
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let result = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = path;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "available_bytes is not supported on this platform",
        ))
    }
}

/// An exclusive lock on a file. The lock is released when this value is
/// dropped.
///
/// The guard borrows the locked [`File`] so the file cannot be dropped while
/// the lock is held.
#[must_use]
pub struct ExclusiveLock<'a> {
    file: &'a File,
}

#[cfg(windows)]
#[allow(unsafe_code)]
impl Drop for ExclusiveLock<'_> {
    fn drop(&mut self) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::IO::OVERLAPPED;
        let handle = self.file.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
        // SAFETY: the handle is valid for the lifetime of this guard and the
        // overlapped structure is zero-initialized, matching the lock range.
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        unsafe {
            windows_sys::Win32::Storage::FileSystem::UnlockFileEx(
                handle,
                0,
                u32::MAX,
                u32::MAX,
                &mut overlapped,
            );
        }
    }
}

#[cfg(unix)]
#[allow(unsafe_code)]
impl Drop for ExclusiveLock<'_> {
    fn drop(&mut self) {
        use std::os::unix::io::AsRawFd;
        let fd = self.file.as_raw_fd();
        // SAFETY: `fd` is a valid open file descriptor for the lifetime of
        // this guard.
        unsafe {
            libc::flock(fd, libc::LOCK_UN);
        }
    }
}

/// Acquires an exclusive, non-blocking lock on `file`.
///
/// # Errors
///
/// Returns an I/O error when the platform call fails. A locked file yields
/// `io::ErrorKind::WouldBlock` (or the platform equivalent).
#[allow(unsafe_code)]
pub fn lock_file_exclusive<'a>(file: &'a File) -> io::Result<ExclusiveLock<'a>> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::Storage::FileSystem::LockFileEx;
        use windows_sys::Win32::System::IO::OVERLAPPED;

        let handle = file.as_raw_handle() as HANDLE;
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        // SAFETY: `handle` is a valid open file handle and `overlapped` points
        // to zero-initialized storage for the duration of the call.
        let ok = unsafe {
            LockFileEx(
                handle,
                windows_sys::Win32::Storage::FileSystem::LOCKFILE_EXCLUSIVE_LOCK
                    | windows_sys::Win32::Storage::FileSystem::LOCKFILE_FAIL_IMMEDIATELY,
                0,
                u32::MAX,
                u32::MAX,
                &mut overlapped,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(ExclusiveLock { file })
    }

    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;

        let fd = file.as_raw_fd();
        // SAFETY: `fd` is a valid open file descriptor.
        let result = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(ExclusiveLock { file })
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = file;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "file locking is not supported on this platform",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use tempfile::TempDir;

    #[test]
    fn available_bytes_reports_nonzero_for_temp_dir() {
        let dir = TempDir::new().expect("temp dir");
        let bytes = available_bytes(dir.path()).expect("available bytes");
        assert!(bytes > 0);
    }

    #[test]
    fn exclusive_lock_blocks_second_acquirer() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("lock.bin");
        let file_a = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)
            .expect("open a");
        let file_b = OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)
            .expect("open b");

        let lock_a = lock_file_exclusive(&file_a).expect("first lock");
        let second = lock_file_exclusive(&file_b);
        assert!(
            second.is_err(),
            "second lock should fail while first is held"
        );
        drop(lock_a);
        let third = lock_file_exclusive(&file_b);
        assert!(third.is_ok(), "lock should be released after drop");
    }
}
