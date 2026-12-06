//! On disk layout of the cache. One base file with every file's metadata and
//! the bit-sliced filters, plus a small delta file with what changed since.
//! Both are written to a temporary file and renamed into place.

use super::sig::{self, Sig, CLASSES, MIN_BITS};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const BASE_MAGIC: &[u8; 8] = b"SCANTC01";
const DELTA_MAGIC: &[u8; 8] = b"SCANTD01";
pub const BASE_FILE: &str = "sig.bin";
/// Fixed part at the start of a base: magic, length, file count, class table.
const TOP: usize = 8 + 8 + 4 + CLASSES * 12;
pub const DELTA_FILE: &str = "delta.bin";
/// Class byte of a file that has no filter and is always read.
pub const NO_SIG: u8 = u8::MAX;

#[derive(Clone)]
pub struct FileRec {
    pub rel: String,
    pub size: u64,
    pub mtime: u64,
    /// When the content behind this record was read. Records whose mtime is
    /// within the freshness window of this time are not trusted.
    pub seen: u64,
    pub flag: u8,
    pub sig: Option<Sig>,
}

#[derive(Clone)]
pub struct DirRec {
    pub rel: String,
    pub mtime: u64,
    pub seen: u64,
}

/// Everything a complete walk learned. Files are sorted by super::order.
pub struct Snapshot {
    pub root: PathBuf,
    pub built_at: u64,
    pub rules: Vec<(PathBuf, u64)>,
    pub dirs: Vec<DirRec>,
    pub files: Vec<FileRec>,
}

/// Changes since the base was written. Gone entries have no record.
#[derive(Default)]
pub struct Delta {
    pub dirs: Vec<(String, Option<DirRec>)>,
    pub files: Vec<(String, Option<FileRec>)>,
}

/// The fixed start of a base: enough to evaluate a query plan over the
/// filters without loading any paths.
pub struct Probe {
    file: File,
    path: PathBuf,
    prefix: u64,
    pub n: usize,
    /// Per class: number of files and file offset of its rows.
    classes: [(u32, u64); CLASSES],
}

/// A loaded base. The header stays one buffer and its arrays are read in place.
pub struct Base {
    probe: Probe,
    /// The header, from the start of the file.
    buf: Map,
    pub built_at: u64,
    rules: Vec<(PathBuf, u64)>,
    n: usize,
    dir_n: usize,
    dir_offsets: usize,
    dir_blob: usize,
    dir_mtime: usize,
    dir_seen: usize,
    offsets: usize,
    blob: usize,
    size: usize,
    mtime: usize,
    flag: usize,
    class: usize,
    slot: usize,
    groups: usize,
    group_n: usize,
}

struct Out(Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
    }
    fn sig(&mut self, sig: Option<&Sig>) {
        match sig {
            None => self.u8(NO_SIG),
            Some(s) => {
                self.u8(s.bits);
                s.words.iter().for_each(|&w| self.u64(w));
            }
        }
    }
}

struct In<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.buf.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap_or_default()))
    }
    fn u64(&mut self) -> Option<u64> {
        self.take(8)
            .map(|b| u64::from_le_bytes(b.try_into().unwrap_or_default()))
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    fn sig(&mut self) -> Option<Option<Sig>> {
        let bits = self.u8()?;
        if bits == NO_SIG {
            return Some(None);
        }
        if !(MIN_BITS..=sig::MAX_BITS).contains(&u32::from(bits)) {
            return None;
        }
        let words = (0..(1usize << bits) / 64)
            .map(|_| self.u64())
            .collect::<Option<Vec<_>>>()?;
        Some(Some(Sig { bits, words }))
    }
}

fn root_str(root: &Path) -> Option<&str> {
    root.to_str()
}

/// Creates DIR readable by its owner only on Unix. The cache holds file
/// names and trigram filters of private trees, so other users get nothing.
pub(super) fn private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        // Folders made by older versions were 0755.
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    fs::create_dir_all(dir)
}

fn write_atomic(
    dir: &Path,
    name: &str,
    fill: impl FnOnce(&mut io::BufWriter<File>) -> io::Result<()>,
) -> io::Result<()> {
    private_dir(dir)?;
    let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = io::BufWriter::new(File::create(&tmp)?);
        fill(&mut f)?;
        // No fsync: a torn file after a crash fails the checks in load and is rebuilt.
        drop(f.into_inner().map_err(io::IntoInnerError::into_error)?);
        fs::rename(&tmp, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Writes a full base and drops the delta. Returns the bytes written.
pub fn write_base(dir: &Path, snap: &Snapshot) -> io::Result<u64> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "path is not UTF-8");
    let root = root_str(&snap.root).ok_or_else(invalid)?;
    let mut members: Vec<Vec<&Sig>> = vec![Vec::new(); CLASSES];
    let mut class = Vec::with_capacity(snap.files.len());
    let mut slot = Vec::with_capacity(snap.files.len());
    for f in &snap.files {
        match &f.sig {
            Some(s) => {
                class.push(s.class() as u8);
                slot.push(members[s.class()].len() as u32);
                members[s.class()].push(s);
            }
            None => {
                class.push(NO_SIG);
                slot.push(0);
            }
        }
    }

    let mut h = Out(Vec::new());
    h.str(env!("CARGO_PKG_VERSION"));
    h.str(root);
    h.u64(snap.built_at);
    h.u32(snap.rules.len() as u32);
    for (p, m) in &snap.rules {
        h.str(p.to_str().ok_or_else(invalid)?);
        h.u64(*m);
    }
    h.u32(snap.dirs.len() as u32);
    let mut off = 0u32;
    h.u32(0);
    for d in &snap.dirs {
        off += d.rel.len() as u32;
        h.u32(off);
    }
    snap.dirs
        .iter()
        .for_each(|d| h.0.extend_from_slice(d.rel.as_bytes()));
    snap.dirs.iter().for_each(|d| h.u64(d.mtime));
    snap.dirs.iter().for_each(|d| h.u64(d.seen));
    // Files are stored by folder: each group names its folder once, each file
    // only its name. Every file is recorded as seen at built_at, which is
    // never later than when it was read.
    h.u32(snap.files.len() as u32);
    let mut off = 0u32;
    h.u32(0);
    for f in &snap.files {
        off += super::name_of(&f.rel).len() as u32;
        h.u32(off);
    }
    snap.files
        .iter()
        .for_each(|f| h.0.extend_from_slice(super::name_of(&f.rel).as_bytes()));
    snap.files.iter().for_each(|f| h.u64(f.size));
    snap.files.iter().for_each(|f| h.u64(f.mtime));
    snap.files.iter().for_each(|f| h.u8(f.flag));
    h.0.extend_from_slice(&class);
    slot.iter().for_each(|&s| h.u32(s));
    let mut groups: Vec<(u32, u32)> = Vec::new();
    for (i, f) in snap.files.iter().enumerate() {
        let parent = super::parent_of(&f.rel);
        if i > 0 && parent == super::parent_of(&snap.files[i - 1].rel) {
            continue;
        }
        let dir = snap
            .dirs
            .binary_search_by(|d| d.rel.as_str().cmp(parent))
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "file outside the walked folders",
                )
            })?;
        groups.push((i as u32, dir as u32));
    }
    h.u32(groups.len() as u32);
    groups.iter().for_each(|&(s, d)| {
        h.u32(s);
        h.u32(d);
    });
    // Header: magic, header length, file count and the class table, all of
    // fixed size so a probe can read them alone, then the body above.
    let prefix = TOP as u64 + h.0.len() as u64;
    let mut top = Out(Vec::with_capacity(TOP));
    top.0.extend_from_slice(BASE_MAGIC);
    top.u64(prefix);
    top.u32(snap.files.len() as u32);
    let mut at = prefix;
    for (c, m) in members.iter().enumerate() {
        top.u32(m.len() as u32);
        top.u64(at);
        at += (m.len().div_ceil(64) << (MIN_BITS as usize + c)) as u64 * 8;
    }
    let mut head = top.0;
    head.extend_from_slice(&h.0);
    // One class at a time, so only one class of rows is in memory at once.
    write_atomic(dir, BASE_FILE, |f| {
        f.write_all(&head)?;
        for (c, m) in members.iter().enumerate() {
            for w in sig::slice(MIN_BITS + c as u32, m) {
                f.write_all(&w.to_le_bytes())?;
            }
        }
        Ok(())
    })?;
    let _ = fs::remove_file(dir.join(DELTA_FILE));
    Ok(at)
}

pub fn write_delta(dir: &Path, base_built_at: u64, delta: &Delta) -> io::Result<()> {
    let mut o = Out(Vec::new());
    o.0.extend_from_slice(DELTA_MAGIC);
    o.str(env!("CARGO_PKG_VERSION"));
    o.u64(base_built_at);
    o.u32(delta.dirs.len() as u32);
    for (rel, d) in &delta.dirs {
        o.str(rel);
        match d {
            Some(d) => {
                o.u8(1);
                o.u64(d.mtime);
                o.u64(d.seen);
            }
            None => o.u8(0),
        }
    }
    o.u32(delta.files.len() as u32);
    for (rel, f) in &delta.files {
        o.str(rel);
        match f {
            Some(f) => {
                o.u8(1);
                o.u64(f.size);
                o.u64(f.mtime);
                o.u64(f.seen);
                o.u8(f.flag);
                o.sig(f.sig.as_ref());
            }
            None => o.u8(0),
        }
    }
    write_atomic(dir, DELTA_FILE, |f| f.write_all(&o.0))
}

pub fn read_delta(dir: &Path, base_built_at: u64) -> Option<Delta> {
    let buf = fs::read(dir.join(DELTA_FILE)).ok()?;
    let mut r = In { buf: &buf, pos: 0 };
    if r.take(8)? != DELTA_MAGIC
        || r.str()? != env!("CARGO_PKG_VERSION")
        || r.u64()? != base_built_at
    {
        return None;
    }
    let mut delta = Delta::default();
    for _ in 0..r.u32()? {
        let rel = r.str()?;
        let rec = match r.u8()? {
            0 => None,
            _ => Some(DirRec {
                rel: rel.clone(),
                mtime: r.u64()?,
                seen: r.u64()?,
            }),
        };
        delta.dirs.push((rel, rec));
    }
    for _ in 0..r.u32()? {
        let rel = r.str()?;
        let rec = match r.u8()? {
            0 => None,
            _ => Some(FileRec {
                rel: rel.clone(),
                size: r.u64()?,
                mtime: r.u64()?,
                seen: r.u64()?,
                flag: r.u8()?,
                sig: r.sig()?,
            }),
        };
        delta.files.push((rel, rec));
    }
    Some(delta)
}

impl Probe {
    /// Reads the fixed start of a base. None when missing or damaged.
    pub fn open(dir: &Path) -> Option<Probe> {
        let path = dir.join(BASE_FILE);
        let mut file = File::open(&path).ok()?;
        let mut top = [0u8; TOP];
        io::Read::read_exact(&mut file, &mut top).ok()?;
        let mut r = In { buf: &top, pos: 0 };
        if r.take(8)? != BASE_MAGIC {
            return None;
        }
        let prefix = r.u64()?;
        let n = r.u32()? as usize;
        let mut classes = [(0u32, 0u64); CLASSES];
        for c in &mut classes {
            *c = (r.u32()?, r.u64()?);
        }
        let probe = Probe {
            file,
            path,
            prefix,
            n,
            classes,
        };
        let len = probe.file.metadata().ok()?.len();
        let rows_fit = (0..CLASSES).all(|c| {
            let bytes = (probe.row_words(c) << (MIN_BITS as usize + c)) as u64 * 8;
            probe.classes[c].1 >= prefix
                && probe.classes[c]
                    .1
                    .checked_add(bytes)
                    .is_some_and(|end| end <= len)
        });
        let counted = probe.classes.iter().map(|c| c.0 as usize).sum::<usize>() <= n;
        (rows_fit && counted && prefix >= TOP as u64).then_some(probe)
    }

    /// Loads the rest of the base. None when it is damaged or of another root.
    pub fn load(self, root: &Path) -> Option<Base> {
        let buf = Map::new(&self.file, usize::try_from(self.prefix).ok()?)?;
        let mut r = In {
            buf: &buf,
            pos: TOP,
        };
        if r.str()? != env!("CARGO_PKG_VERSION") || Path::new(&r.str()?) != root {
            return None;
        }
        let built_at = r.u64()?;
        let rules = (0..r.u32()?)
            .map(|_| Some((PathBuf::from(r.str()?), r.u64()?)))
            .collect::<Option<Vec<_>>>()?;
        let dir_n = r.u32()? as usize;
        let dir_offsets = r.pos;
        r.take((dir_n + 1) * 4)?;
        let dir_blob = r.pos;
        let dir_blob_len = u32_at(&buf, dir_offsets, dir_n) as usize;
        r.take(dir_blob_len)?;
        let dir_mtime = r.pos;
        r.take(dir_n * 8)?;
        let dir_seen = r.pos;
        r.take(dir_n * 8)?;
        let n = r.u32()? as usize;
        let offsets = r.pos;
        r.take((n + 1) * 4)?;
        let blob = r.pos;
        r.take(u32_at(&buf, offsets, n) as usize)?;
        let size = r.pos;
        r.take(n * 8)?;
        let mtime = r.pos;
        r.take(n * 8)?;
        let flag = r.pos;
        r.take(n)?;
        let class = r.pos;
        r.take(n)?;
        let slot = r.pos;
        r.take(n * 4)?;
        let group_n = r.u32()? as usize;
        let groups = r.pos;
        r.take(group_n * 8)?;
        if n != self.n {
            return None;
        }
        let base = Base {
            probe: self,
            buf,
            built_at,
            rules,
            n,
            dir_n,
            dir_offsets,
            dir_blob,
            dir_mtime,
            dir_seen,
            offsets,
            blob,
            size,
            mtime,
            flag,
            class,
            slot,
            groups,
            group_n,
        };
        base.consistent().then_some(base)
    }

    /// Words per row in a class.
    pub fn row_words(&self, class: usize) -> usize {
        (self.classes[class].0 as usize).div_ceil(64)
    }

    pub fn read_row(&self, class: usize, row: usize) -> io::Result<Vec<u64>> {
        let words = self.row_words(class);
        let mut buf = vec![0u8; words * 8];
        let at = self.classes[class].1 + (row * words * 8) as u64;
        read_exact_at(&self.file, &mut buf, at)?;
        Ok(buf
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| u64::from_le_bytes(*c))
            .collect())
    }

    /// Every filter of one class, by slot. Used only when the base is rewritten.
    pub fn class_sigs(&self, class: usize) -> io::Result<Vec<Sig>> {
        let bits = MIN_BITS + class as u32;
        let words = self.row_words(class) * (1usize << bits);
        let mut buf = vec![0u8; words * 8];
        read_exact_at(&self.file, &mut buf, self.classes[class].1)?;
        let rows: Vec<u64> = buf
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| u64::from_le_bytes(*c))
            .collect();
        Ok(sig::unslice(bits, self.classes[class].0 as usize, &rows))
    }

    /// Marks the base as recently used, for least recently used eviction.
    pub fn touch(&self, now: std::time::SystemTime) {
        let old = self
            .file
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|m| now.duration_since(m).is_ok_and(|d| d.as_secs() > 60));
        if old {
            if let Ok(f) = File::options().append(true).open(&self.path) {
                let _ = f.set_modified(now);
            }
        }
    }
}

impl Base {
    /// None when the file is missing, damaged, from another scant version or
    /// another root.
    pub fn load(dir: &Path, root: &Path) -> Option<Base> {
        Probe::open(dir)?.load(root)
    }

    /// Offsets grow, string bounds stay inside their blob, classes and slots
    /// are in range and groups are increasing. Accessors rely on this.
    fn consistent(&self) -> bool {
        let rising = |at: usize, n: usize| {
            (0..n).all(|i| u32_at(&self.buf, at, i) <= u32_at(&self.buf, at, i + 1))
        };
        let classes_ok = (0..self.n).all(|i| {
            let c = self.class(i);
            c == NO_SIG
                || (usize::from(c) < CLASSES && self.slot(i) < self.probe.classes[usize::from(c)].0)
        });
        let groups_ok = (self.n == 0 || (self.group_n > 0 && self.group(0).0 == 0))
            && (0..self.group_n).all(|k| {
                let (start, dir) = self.group(k);
                start < self.n && dir < self.dir_n && (k == 0 || self.group(k - 1).0 < start)
            });
        rising(self.dir_offsets, self.dir_n)
            && rising(self.offsets, self.n)
            && classes_ok
            && groups_ok
    }

    /// Checks up to n recorded rule files from index from. None past the end.
    pub fn rules_unchanged(
        &self,
        from: usize,
        n: usize,
        stamp: impl Fn(&Path) -> u64,
    ) -> Option<bool> {
        let chunk = self.rules.get(from..)?.iter().take(n);
        (from < self.rules.len()).then(|| chunk.clone().all(|(p, m)| stamp(p) == *m))
    }

    /// Recorded rule files of one folder: its ignore files and its git exclude.
    pub fn rules_in(&self, dir_abs: &Path) -> Vec<&PathBuf> {
        let exclude = dir_abs.join(".git").join("info").join("exclude");
        self.rules
            .iter()
            .map(|(p, _)| p)
            .filter(|p| p.parent() == Some(dir_abs) || **p == exclude)
            .collect()
    }

    fn str_at(&self, offsets: usize, blob: usize, i: usize) -> &str {
        let (a, b) = (
            u32_at(&self.buf, offsets, i) as usize,
            u32_at(&self.buf, offsets, i + 1) as usize,
        );
        std::str::from_utf8(&self.buf[blob + a..blob + b]).unwrap_or_default()
    }

    pub fn dir_len(&self) -> usize {
        self.dir_n
    }

    pub fn dir_rel(&self, i: usize) -> &str {
        self.str_at(self.dir_offsets, self.dir_blob, i)
    }

    pub fn dir_stamp(&self, i: usize) -> (u64, u64) {
        (
            u64_at(&self.buf, self.dir_mtime, i),
            u64_at(&self.buf, self.dir_seen, i),
        )
    }

    pub fn size(&self, i: usize) -> u64 {
        u64_at(&self.buf, self.size, i)
    }

    pub fn mtime(&self, i: usize) -> u64 {
        u64_at(&self.buf, self.mtime, i)
    }

    /// Every base file counts as seen when the build started.
    pub fn seen(&self, _i: usize) -> u64 {
        self.built_at
    }

    pub fn flag(&self, i: usize) -> u8 {
        self.buf[self.flag + i]
    }

    pub fn class(&self, i: usize) -> u8 {
        self.buf[self.class + i]
    }

    pub fn slot(&self, i: usize) -> u32 {
        u32_at(&self.buf, self.slot, i)
    }

    /// Start of every folder's run of files.
    /// First file and folder number of group k.
    fn group(&self, k: usize) -> (usize, usize) {
        (
            u32_at(&self.buf, self.groups, 2 * k) as usize,
            u32_at(&self.buf, self.groups, 2 * k + 1) as usize,
        )
    }

    pub fn group_count(&self) -> usize {
        self.group_n
    }

    /// The files of group k, which all sit in one folder.
    pub fn group_range(&self, k: usize) -> std::ops::Range<usize> {
        let end = if k + 1 < self.group_n {
            self.group(k + 1).0
        } else {
            self.n
        };
        self.group(k).0..end
    }

    pub fn group_dir(&self, k: usize) -> &str {
        self.dir_rel(self.group(k).1)
    }

    /// The group of the folder with this path.
    pub fn group_of_dir(&self, dir: &str) -> Option<usize> {
        let (mut lo, mut hi) = (0, self.group_n);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.group_dir(mid).cmp(dir) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(mid),
            }
        }
        None
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn name(&self, i: usize) -> &str {
        self.str_at(self.offsets, self.blob, i)
    }

    /// Index of a path.
    pub fn find(&self, rel: &str) -> Option<usize> {
        let range = self.group_range(self.group_of_dir(super::parent_of(rel))?);
        let name = super::name_of(rel);
        let (mut lo, mut hi) = (range.start, range.end);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.name(mid).cmp(name) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(mid),
            }
        }
        None
    }
}

/// A base keeps the probe it was loaded from, so a loaded base answers
/// everything a probe does: row reads, filter classes, touch.
impl std::ops::Deref for Base {
    type Target = Probe;
    fn deref(&self) -> &Probe {
        &self.probe
    }
}

/// The header of a base, read into memory.
struct Map(Vec<u8>);

impl Map {
    fn new(file: &File, len: usize) -> Option<Map> {
        let mut buf = vec![0u8; len];
        read_exact_at(file, &mut buf, 0).ok()?;
        Some(Map(buf))
    }
}

impl std::ops::Deref for Map {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

fn u32_at(buf: &[u8], at: usize, i: usize) -> u32 {
    let p = at + i * 4;
    u32::from_le_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]])
}

fn u64_at(buf: &[u8], at: usize, i: usize) -> u64 {
    let p = at + i * 8;
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[p..p + 8]);
    u64::from_le_bytes(b)
}

#[cfg(unix)]
fn read_exact_at(f: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, buf, at)
}

#[cfg(windows)]
fn read_exact_at(f: &File, mut buf: &mut [u8], mut at: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        match f.seek_read(buf, at)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => {
                buf = &mut buf[n..];
                at += n as u64;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(root: &Path) -> Snapshot {
        let mut signer = sig::Signer::default();
        let files = ["a.rs", "src/b.rs", "src/c.rs"]
            .iter()
            .map(|rel| FileRec {
                rel: rel.to_string(),
                size: 10,
                mtime: 5,
                seen: 9_000_000_000,
                flag: 0,
                sig: Some(signer.sign(rel.as_bytes())),
            })
            .collect();
        let dirs = ["", "src"]
            .iter()
            .map(|rel| DirRec {
                rel: rel.to_string(),
                mtime: 1,
                seen: 2,
            })
            .collect();
        Snapshot {
            root: root.to_path_buf(),
            built_at: 7,
            rules: Vec::new(),
            dirs,
            files,
        }
    }

    #[test]
    fn base_roundtrip_and_other_root_is_rejected() {
        let dir = std::env::temp_dir().join(format!("scant-store-{}", std::process::id()));
        let root = std::env::temp_dir().join("scant-root-a");
        write_base(&dir, &snapshot(&root)).unwrap();
        let base = Base::load(&dir, &root).expect("own root loads");
        assert_eq!(base.len(), 3);
        assert_eq!(base.name(1), "b.rs");
        assert_eq!(base.name(0), "a.rs");
        assert_eq!(base.find("src/c.rs"), Some(2));
        assert_eq!(base.find("src/d.rs"), None);
        assert_eq!(base.group_count(), 2);
        assert_eq!(base.group_range(1), 1..3);
        assert_eq!(base.group_dir(1), "src");
        assert!(Base::load(&dir, &std::env::temp_dir().join("scant-root-b")).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_base_is_rejected() {
        let dir = std::env::temp_dir().join(format!("scant-store-bad-{}", std::process::id()));
        let root = std::env::temp_dir().join("scant-root-a");
        write_base(&dir, &snapshot(&root)).unwrap();
        let path = dir.join(BASE_FILE);
        let mut bytes = fs::read(&path).unwrap();
        for cut in [10, 40, bytes.len() / 2] {
            fs::write(&path, &bytes[..cut]).unwrap();
            assert!(Base::load(&dir, &root).is_none(), "cut at {cut}");
        }
        bytes[20] ^= 0xFF;
        fs::write(&path, &bytes).unwrap();
        assert!(Base::load(&dir, &root).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
