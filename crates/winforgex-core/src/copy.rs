use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

use crate::error::{Error, Result};
use crate::progress::CancelToken;

pub const DEFAULT_COPY_BUFFER_SIZE: usize = 4 * 1024 * 1024;
pub const SMALL_FILE_STATVFS_THRESHOLD: u64 = 1024 * 1024;

#[cfg(target_os = "macos")]
const F_RDAHEAD: i32 = 45;

#[cfg(target_os = "macos")]
extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

/// Hint the kernel to perform sequential read-ahead on a source file descriptor.
#[cfg(target_os = "macos")]
pub fn enable_readahead(file: &File) {
    unsafe {
        let _ = fcntl(file.as_raw_fd(), F_RDAHEAD, 1i32);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn enable_readahead(_file: &File) {}

#[repr(C)]
struct StatVfs {
    f_bsize: u64,
    f_frsize: u64,
    f_blocks: u32,
    f_bfree: u32,
    f_bavail: u32,
    f_files: u32,
    f_ffree: u32,
    f_favail: u32,
    f_fsid: u64,
    f_flag: u64,
    f_namemax: u64,
}

#[cfg(target_os = "macos")]
extern "C" {
    fn statvfs(path: *const i8, buf: *mut StatVfs) -> i32;
}

#[cfg(target_os = "macos")]
pub fn free_space_bytes(path: &Path) -> Result<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| Error::InvalidInput(format!("path contains NUL byte: {}", path.display())))?;
    let mut stat = std::mem::MaybeUninit::<StatVfs>::zeroed();
    let rc = unsafe { statvfs(c_path.as_ptr(), stat.as_mut_ptr()) };
    if rc != 0 {
        return Err(Error::Io(io::Error::last_os_error()));
    }
    let stat = unsafe { stat.assume_init() };
    Ok(stat.f_frsize.saturating_mul(u64::from(stat.f_bavail)))
}

#[cfg(not(target_os = "macos"))]
pub fn free_space_bytes(_path: &Path) -> Result<u64> {
    Ok(u64::MAX)
}

pub fn read_exact_retry(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    loop {
        match reader.read(buf) {
            Ok(n) => return Ok(n),
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

pub fn write_all_retry(writer: &mut impl Write, mut buf: &[u8]) -> io::Result<()> {
    while !buf.is_empty() {
        match writer.write(buf) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "failed to write whole buffer",
                ));
            }
            Ok(n) => buf = &buf[n..],
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Copies a single file using a caller-owned reusable buffer.
pub fn copy_file_with_buffer<F>(
    src_path: &Path,
    dst_path: &Path,
    buffer: &mut [u8],
    cancel: &CancelToken,
    mut on_chunk: F,
) -> Result<u64>
where
    F: FnMut(u64),
{
    let mut src = File::open(src_path)?;
    enable_readahead(&src);
    let mut dst = File::create(dst_path)?;
    let mut copied = 0u64;

    loop {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let n = read_exact_retry(&mut src, buffer)?;
        if n == 0 {
            break;
        }
        write_all_retry(&mut dst, &buffer[..n])?;
        copied += n as u64;
        on_chunk(copied);
    }

    Ok(copied)
}

pub fn random_bytes_16() -> Result<[u8; 16]> {
    let mut out = [0u8; 16];
    let mut urandom = File::open("/dev/urandom")?;
    urandom.read_exact(&mut out)?;
    Ok(out)
}

pub fn random_msdos_volume_name(prefix: &str, len: usize) -> Result<String> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let seed = random_bytes_16()?;
    let mut name = String::from(prefix);
    for i in 0..len {
        let idx = usize::from(seed[i % seed.len()]) % ALPHABET.len();
        name.push(ALPHABET[idx] as char);
    }
    Ok(name)
}
