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
    use rustix::fs::{AtFlags, FileType, Mode, OFlags};
    use std::os::fd::OwnedFd;
    use std::path::{Path, PathBuf};

    pub struct Dir {
        fd: Option<OwnedFd>,
        path: PathBuf,
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    const OPEN_FLAGS: OFlags = OFlags::PATH.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const OPEN_FLAGS: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::CLOEXEC);

    impl Dir {
        pub fn open(path: &Path) -> Dir {
            Dir {
                fd: rustix::fs::open(path, OPEN_FLAGS, Mode::empty()).ok(),
                path: path.to_path_buf(),
            }
        }

        /// Follows symlinks, like std::fs::metadata.
        pub fn stat(&self, name: &str) -> Option<Stat> {
            let Some(fd) = &self.fd else {
                return Stat::path(&self.path.join(name));
            };
            let st = rustix::fs::statat(fd, name, AtFlags::empty()).ok()?;
            if FileType::from_raw_mode(st.st_mode as _) == FileType::Directory {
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
