//! Size and modification time of many files in one folder. On Unix the folder
//! is opened once and each file is looked up relative to it, which skips the
//! path walk the kernel would do for every full path.

use std::path::Path;
use std::time::UNIX_EPOCH;

/// Modification time in nanoseconds since the Unix epoch, 0 when unknown.
pub fn mtime_ns(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stat {
    pub size: u64,
    pub mtime: u64,
}

impl Stat {
    pub fn of(meta: &std::fs::Metadata) -> Stat {
        Stat {
            size: meta.len(),
            mtime: mtime_ns(meta),
        }
    }

    pub fn path(path: &Path) -> Option<Stat> {
        std::fs::metadata(path).ok().map(|m| Stat::of(&m))
    }
}

#[cfg(unix)]
mod imp {
    use super::Stat;
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    pub struct Dir {
        fd: libc::c_int,
        path: PathBuf,
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    const OPEN_FLAGS: libc::c_int = libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const OPEN_FLAGS: libc::c_int = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;

    impl Dir {
        pub fn open(path: &Path) -> Dir {
            let fd = CString::new(path.as_os_str().as_bytes())
                // SAFETY: the pointer is a valid NUL terminated string for the call.
                .map_or(-1, |c| unsafe { libc::open(c.as_ptr(), OPEN_FLAGS) });
            Dir {
                fd,
                path: path.to_path_buf(),
            }
        }

        /// Follows symlinks, like std::fs::metadata.
        pub fn stat(&self, name: &str) -> Option<Stat> {
            if self.fd < 0 {
                return Stat::path(&self.path.join(name));
            }
            let c = CString::new(name).ok()?;
            // SAFETY: an all zero stat is a valid value, and fstatat only writes
            // into it. The fd is open for the lifetime of self.
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            let rc = unsafe { libc::fstatat(self.fd, c.as_ptr(), &mut st, 0) };
            if rc != 0 || (st.st_mode & libc::S_IFMT) == libc::S_IFDIR {
                return None;
            }
            let (sec, nsec) = (st.st_mtime as i64, st.st_mtime_nsec as i64);
            let mtime = if sec < 0 {
                0
            } else {
                (sec as u64).saturating_mul(1_000_000_000) + nsec as u64
            };
            Some(Stat {
                size: st.st_size as u64,
                mtime,
            })
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            if self.fd >= 0 {
                // SAFETY: the fd was opened by Dir::open and is closed once.
                unsafe { libc::close(self.fd) };
            }
        }
    }
}

#[cfg(not(unix))]
mod imp {
    use super::Stat;
    use std::path::{Path, PathBuf};

    pub struct Dir {
        path: PathBuf,
    }

    impl Dir {
        pub fn open(path: &Path) -> Dir {
            Dir {
                path: path.to_path_buf(),
            }
        }

        pub fn stat(&self, name: &str) -> Option<Stat> {
            std::fs::metadata(self.path.join(name))
                .ok()
                .filter(|m| !m.is_dir())
                .map(|m| Stat::of(&m))
        }
    }
}

pub use imp::Dir;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_std_metadata() {
        let dir = std::env::temp_dir().join(format!("scant-fstat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        let d = Dir::open(&dir);
        assert_eq!(d.stat("a.txt"), Stat::path(&dir.join("a.txt")));
        assert_eq!(d.stat("missing.txt"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
