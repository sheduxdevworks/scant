//! On disk trigram index. One index per root covers every folder below it.
//! Size tricks: ASCII case folded trigrams, file level postings only, trigrams
//! present in more than half of the files are dropped, delta varint lists.

pub mod daemon;

use crate::noise::{self, Reason};
use crate::plan::Plan;
use crate::walk::{self, WalkSpec};
use ignore::WalkState;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DIR: &str = ".scant";
const FILE: &str = "index.bin";
const MAGIC: &[u8; 8] = b"SCANT002";
const DAEMON_FILE: &str = "daemon";
const FRESH_NS: u64 = 2_000_000_000;
const FLAG_ALWAYS_SCAN: u8 = 5;
const MIN_FILES_FOR_STOPS: usize = 64;
/// A trigram present in more than 1/STOP_DIVISOR of the files is dropped.
const STOP_DIVISOR: usize = 4;

struct Entry {
    rel: String,
    mtime: u64,
    size: u32,
    flag: u8,
}

pub struct Index {
    root: PathBuf,
    built_at: u64,
    files: Vec<Entry>,
    stops: Vec<u32>,
    keys: Vec<u32>,
    offsets: Vec<u32>,
    postings: Vec<u8>,
}

pub struct Stats {
    pub files: usize,
    pub indexed: usize,
    pub grams: usize,
    pub stops: usize,
    pub index_bytes: u64,
    pub source_bytes: u64,
}

pub fn daemon_path(root: &Path) -> PathBuf {
    root.join(DIR).join(DAEMON_FILE)
}

/// Relative path with forward slashes on every platform, so index keys compare equal everywhere.
pub fn rel_string(rel: &Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn now_ns() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

fn mtime_ns(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as u64)
}

fn key(a: u8, b: u8, c: u8) -> u32 {
    (u32::from(a.to_ascii_lowercase()) << 16)
        | (u32::from(b.to_ascii_lowercase()) << 8)
        | u32::from(c.to_ascii_lowercase())
}

fn grams_of(data: &[u8]) -> Vec<u32> {
    let mut out: Vec<u32> = data
        .split(|&b| b == b'\n')
        .flat_map(|line| line.windows(3))
        .map(|w| key(w[0], w[1], w[2]))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Flag 0 means indexed. Other flags name the noise reason, or 5 for unreadable.
fn index_file(path: &Path, size: u64) -> (u8, Vec<u32>) {
    if noise::is_generated(path) {
        return (Reason::Generated as u8, Vec::new());
    }
    if size > noise::MAX_BYTES {
        return (Reason::Large as u8, Vec::new());
    }
    let Ok(data) = fs::read(path) else {
        return (FLAG_ALWAYS_SCAN, Vec::new());
    };
    match noise::classify(&data) {
        Some(reason) => (reason as u8, Vec::new()),
        None => (0, grams_of(&data)),
    }
}

pub fn build(root: &Path) -> Result<Stats, String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    let built_at = now_ns();
    let listed = list_files(&root)?;
    let source_bytes = listed.iter().map(|f| f.1).sum();
    let (flags, lists) = scan_all(&root, &listed);
    let indexed = flags.iter().filter(|&&f| f == 0).count();
    let stop_above = if indexed >= MIN_FILES_FOR_STOPS {
        indexed / STOP_DIVISOR
    } else {
        usize::MAX
    };
    let (mut stops, mut keys): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
    for (g, ids) in &lists {
        if ids.len() > stop_above {
            stops.push(*g)
        } else {
            keys.push(*g)
        }
    }
    stops.sort_unstable();
    keys.sort_unstable();
    let (offsets, postings) = encode_postings(&keys, &lists);
    let files = listed
        .into_iter()
        .zip(flags)
        .map(|((rel, size, mtime), flag)| Entry {
            rel,
            mtime,
            size: size.min(u64::from(u32::MAX)) as u32,
            flag,
        })
        .collect();
    let index = Index {
        root: root.clone(),
        built_at,
        files,
        stops,
        keys,
        offsets,
        postings,
    };
    let index_bytes = index.save()?;
    Ok(Stats {
        files: index.files.len(),
        indexed,
        grams: index.keys.len(),
        stops: index.stops.len(),
        index_bytes,
        source_bytes,
    })
}

type Listed = Vec<(String, u64, u64)>;

/// One worker's output: file flags and its partial postings.
type Shard = (Vec<(usize, u8)>, HashMap<u32, Vec<u32>>);

fn list_files(root: &Path) -> Result<Listed, String> {
    let (tx, rx) = mpsc::channel();
    walk::parallel(&WalkSpec::standard(root.to_path_buf()))?.run(|| {
        let tx = tx.clone();
        Box::new(move |entry| {
            if let Ok(e) = entry {
                if e.file_type().is_some_and(|t| t.is_file()) {
                    if let Ok(m) = e.metadata() {
                        let _ = tx.send((e.into_path(), m.len(), mtime_ns(&m)));
                    }
                }
            }
            WalkState::Continue
        })
    });
    drop(tx);
    let mut listed: Listed = rx
        .into_iter()
        .filter_map(|(p, s, m)| p.strip_prefix(root).ok().map(|r| (rel_string(r), s, m)))
        .collect();
    listed.sort();
    Ok(listed)
}

fn scan_all(root: &Path, listed: &Listed) -> (Vec<u8>, HashMap<u32, Vec<u32>>) {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let shards: Vec<Shard> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut flags = Vec::new();
                    let mut lists: HashMap<u32, Vec<u32>> = HashMap::new();
                    loop {
                        let id = next.fetch_add(1, Ordering::Relaxed);
                        let Some((rel, size, _)) = listed.get(id) else {
                            break;
                        };
                        let (flag, grams) = index_file(&root.join(rel), *size);
                        flags.push((id, flag));
                        for g in grams {
                            lists.entry(g).or_default().push(id as u32);
                        }
                    }
                    (flags, lists)
                })
            })
            .collect();
        workers.into_iter().filter_map(|w| w.join().ok()).collect()
    });
    let mut flags = vec![FLAG_ALWAYS_SCAN; listed.len()];
    let mut merged: HashMap<u32, Vec<u32>> = HashMap::new();
    for (shard_flags, lists) in shards {
        for (id, flag) in shard_flags {
            flags[id] = flag;
        }
        for (g, ids) in lists {
            merged.entry(g).or_default().extend(ids);
        }
    }
    merged.values_mut().for_each(|ids| ids.sort_unstable());
    (flags, merged)
}

fn encode_postings(keys: &[u32], lists: &HashMap<u32, Vec<u32>>) -> (Vec<u32>, Vec<u8>) {
    let mut offsets = Vec::with_capacity(keys.len() + 1);
    let mut postings = Vec::new();
    for g in keys {
        offsets.push(postings.len() as u32);
        encode_list(&mut postings, &lists[g]);
    }
    offsets.push(postings.len() as u32);
    (offsets, postings)
}

/// Golomb-Rice coded gaps: count, k, then unary quotient plus k remainder bits per gap.
fn encode_list(out: &mut Vec<u8>, ids: &[u32]) {
    let span = ids.last().map_or(1, |&l| l as usize + 1);
    let mean_gap = (span / ids.len().max(1)).max(1);
    let k = mean_gap.ilog2();
    put_varint(out, ids.len() as u32);
    out.push(k as u8);
    let mut bits = BitWriter {
        out,
        acc: 0,
        held: 0,
    };
    let mut prev = -1i64;
    for &id in ids {
        let gap = (i64::from(id) - prev - 1) as u32;
        prev = i64::from(id);
        bits.unary(gap >> k);
        bits.write(gap & ((1u32 << k) - 1), k);
    }
    bits.finish();
}

struct BitWriter<'a> {
    out: &'a mut Vec<u8>,
    acc: u64,
    held: u32,
}

impl BitWriter<'_> {
    fn write(&mut self, value: u32, nbits: u32) {
        self.acc = (self.acc << nbits) | u64::from(value);
        self.held += nbits;
        while self.held >= 8 {
            self.held -= 8;
            self.out.push((self.acc >> self.held) as u8);
        }
        self.acc &= (1u64 << self.held) - 1;
    }

    fn unary(&mut self, mut q: u32) {
        while q >= 31 {
            self.write(u32::MAX >> 1, 31);
            q -= 31;
        }
        self.write((((1u64 << q) - 1) << 1) as u32, q + 1);
    }

    fn finish(&mut self) {
        if self.held > 0 {
            self.out.push((self.acc << (8 - self.held)) as u8);
        }
    }
}

struct BitReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl BitReader<'_> {
    fn bit(&mut self) -> u32 {
        let byte = self.buf.get(self.pos / 8).copied().unwrap_or(0);
        let bit = (byte >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        u32::from(bit)
    }

    fn bits(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, _| (v << 1) | self.bit())
    }

    fn unary(&mut self) -> u32 {
        let mut q = 0;
        while self.bit() == 1 {
            q += 1;
        }
        q
    }
}

fn put_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.buf.get(self.pos..self.pos + n)?;
        self.pos += n;
        Some(s)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn varint(&mut self) -> Option<u32> {
        let (mut v, mut shift) = (0u32, 0);
        loop {
            let byte = self.take(1)?[0];
            v |= u32::from(byte & 0x7f).checked_shl(shift)?;
            shift += 7;
            if byte < 0x80 {
                return Some(v);
            }
        }
    }
    fn deltas(&mut self) -> Option<Vec<u32>> {
        let n = self.varint()? as usize;
        let mut out = Vec::with_capacity(n);
        let mut prev = 0u32;
        for _ in 0..n {
            prev += self.varint()?;
            out.push(prev);
        }
        Some(out)
    }
}

impl Index {
    fn save(&self) -> Result<u64, String> {
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&self.built_at.to_le_bytes());
        b.extend_from_slice(&(self.files.len() as u32).to_le_bytes());
        let mut prev = "";
        for e in &self.files {
            let shared = common_prefix(prev, &e.rel);
            put_varint(&mut b, shared as u32);
            put_varint(&mut b, (e.rel.len() - shared) as u32);
            b.extend_from_slice(&e.rel.as_bytes()[shared..]);
            b.extend_from_slice(&e.mtime.to_le_bytes());
            b.extend_from_slice(&e.size.to_le_bytes());
            b.push(e.flag);
            prev = &e.rel;
        }
        put_varint(&mut b, self.stops.len() as u32);
        put_deltas(&mut b, &self.stops);
        put_varint(&mut b, self.keys.len() as u32);
        put_deltas(&mut b, &self.keys);
        let lengths: Vec<u32> = self.offsets.windows(2).map(|w| w[1] - w[0]).collect();
        lengths.iter().for_each(|&l| put_varint(&mut b, l));
        put_varint(&mut b, self.postings.len() as u32);
        b.extend_from_slice(&self.postings);
        let dir = self.root.join(DIR);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        fs::write(dir.join(".gitignore"), "*\n").map_err(|e| e.to_string())?;
        let tmp = dir.join("index.tmp");
        fs::write(&tmp, &b).map_err(|e| e.to_string())?;
        fs::rename(&tmp, dir.join(FILE)).map_err(|e| e.to_string())?;
        Ok(b.len() as u64)
    }

    fn load(path: &Path, root: &Path) -> Option<Index> {
        let buf = fs::read(path).ok()?;
        let mut r = Reader { buf: &buf, pos: 0 };
        if r.take(8)? != MAGIC {
            return None;
        }
        let built_at = r.u64()?;
        let n = r.u32()? as usize;
        let mut files: Vec<Entry> = Vec::with_capacity(n);
        let mut prev = String::new();
        for _ in 0..n {
            let shared = r.varint()? as usize;
            let tail = r.varint()? as usize;
            let mut rel = prev.get(..shared)?.to_string();
            rel.push_str(std::str::from_utf8(r.take(tail)?).ok()?);
            let mtime = r.u64()?;
            let size = r.u32()?;
            files.push(Entry {
                rel: rel.clone(),
                mtime,
                size,
                flag: r.take(1)?[0],
            });
            prev = rel;
        }
        let stops = r.deltas()?;
        let keys = r.deltas()?;
        let mut offsets = Vec::with_capacity(keys.len() + 1);
        let mut at = 0u32;
        offsets.push(0);
        for _ in 0..keys.len() {
            at += r.varint()?;
            offsets.push(at);
        }
        let post_n = r.varint()? as usize;
        let postings = r.take(post_n)?.to_vec();
        Some(Index {
            root: root.to_path_buf(),
            built_at,
            files,
            stops,
            keys,
            offsets,
            postings,
        })
    }

    pub fn load_root(root: &Path) -> Option<Index> {
        Index::load(&root.join(DIR).join(FILE), root)
    }

    /// Relative paths of files the plan allows. None means every file.
    pub fn candidate_rels(&self, plan: &Plan) -> Option<Vec<&str>> {
        let allowed = self.candidates(plan)?;
        let rels = self
            .files
            .iter()
            .zip(allowed)
            .filter(|(e, ok)| *ok || e.flag == FLAG_ALWAYS_SCAN);
        Some(rels.map(|(e, _)| e.rel.as_str()).collect())
    }

    /// Files that differ from the index right now: new, changed, or too fresh to trust.
    pub fn stale_paths(&self) -> Vec<String> {
        let Ok(listed) = list_files(&self.root) else {
            return Vec::new();
        };
        listed
            .into_iter()
            .filter(|(rel, size, mtime)| {
                match self.files.binary_search_by(|e| e.rel.as_str().cmp(rel)) {
                    Ok(i) => !self.unchanged(&self.files[i], *size, *mtime),
                    Err(_) => true,
                }
            })
            .map(|(rel, _, _)| rel)
            .collect()
    }

    fn unchanged(&self, e: &Entry, size: u64, mtime: u64) -> bool {
        e.mtime == mtime
            && u64::from(e.size) == size.min(u64::from(u32::MAX))
            && mtime + FRESH_NS < self.built_at
            && e.flag != FLAG_ALWAYS_SCAN
    }

    /// Nearest index at or above start.
    pub fn find(start: &Path) -> Option<Index> {
        let abs = std::path::absolute(start).ok()?;
        abs.ancestors()
            .find_map(|dir| Index::load(&dir.join(DIR).join(FILE), dir))
    }

    fn decode(&self, i: usize) -> Vec<u32> {
        let bytes = &self.postings[self.offsets[i] as usize..self.offsets[i + 1] as usize];
        let mut head = Reader { buf: bytes, pos: 0 };
        let (Some(count), Some(k)) = (head.varint(), head.take(1).map(|b| u32::from(b[0]))) else {
            return Vec::new();
        };
        let mut bits = BitReader {
            buf: &bytes[head.pos..],
            pos: 0,
        };
        let mut out = Vec::with_capacity(count as usize);
        let mut next = 0u32;
        for _ in 0..count {
            let gap = (bits.unary() << k) | bits.bits(k);
            out.push(next + gap);
            next += gap + 1;
        }
        out
    }

    /// None means every file is a candidate.
    pub fn candidates(&self, plan: &Plan) -> Option<Vec<bool>> {
        let ids = self.resolve(plan)?;
        let mut allowed = vec![false; self.files.len()];
        ids.into_iter().for_each(|id| allowed[id as usize] = true);
        Some(allowed)
    }

    fn resolve(&self, plan: &Plan) -> Option<Vec<u32>> {
        match plan {
            Plan::Any => None,
            Plan::Lit(s) => self.eval_literal(s),
            Plan::And(parts) => parts
                .iter()
                .filter_map(|p| self.resolve(p))
                .reduce(|a, b| intersect(&a, &b)),
            Plan::Or(parts) => {
                let sets: Option<Vec<Vec<u32>>> = parts.iter().map(|p| self.resolve(p)).collect();
                sets.map(|s| {
                    let mut all: Vec<u32> = s.into_iter().flatten().collect();
                    all.sort_unstable();
                    all.dedup();
                    all
                })
            }
        }
    }

    fn eval_literal(&self, s: &[u8]) -> Option<Vec<u32>> {
        let mut grams = grams_of(s);
        grams.retain(|g| self.stops.binary_search(g).is_err());
        let mut lists = Vec::new();
        for g in grams {
            match self.keys.binary_search(&g) {
                Ok(i) => lists.push(self.decode(i)),
                Err(_) => return Some(Vec::new()),
            }
        }
        lists.sort_by_key(Vec::len);
        lists.into_iter().reduce(|a, b| intersect(&a, &b))
    }

    /// True when the index proves this file cannot match: it is unchanged since
    /// the build and is either noise or outside the candidate set.
    pub fn can_skip(&self, abs: &Path, st: crate::stat::Stat, allowed: Option<&[bool]>) -> bool {
        let Some(rel) = abs.strip_prefix(&self.root).ok().map(rel_string) else {
            return false;
        };
        let Ok(id) = self
            .files
            .binary_search_by(|e| e.rel.as_str().cmp(rel.as_str()))
        else {
            return false;
        };
        let e = &self.files[id];
        if !self.unchanged(e, st.size, st.mtime) {
            return false;
        }
        e.flag != 0 || allowed.is_some_and(|a| !a[id])
    }
}

fn common_prefix(a: &str, b: &str) -> usize {
    let n = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    (0..=n).rev().find(|&i| b.is_char_boundary(i)).unwrap_or(0)
}

fn put_deltas(out: &mut Vec<u8>, sorted: &[u32]) {
    let mut prev = 0u32;
    for &v in sorted {
        put_varint(out, v - prev);
        prev = v;
    }
}

fn intersect(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(ids: &[u32]) {
        let mut blob = Vec::new();
        encode_list(&mut blob, ids);
        let index = Index {
            root: PathBuf::new(),
            built_at: 0,
            files: Vec::new(),
            stops: Vec::new(),
            keys: vec![1],
            offsets: vec![0, blob.len() as u32],
            postings: blob,
        };
        assert_eq!(index.decode(0), ids);
    }

    #[test]
    fn rice_roundtrip_edge_cases() {
        roundtrip(&[0]);
        roundtrip(&[7]);
        roundtrip(&[0, 1, 2, 3, 4, 5]);
        roundtrip(&[3, 900_000, 900_001]);
        roundtrip(&[0, 100, 5_000, 5_001, 4_000_000]);
        let dense: Vec<u32> = (0..5000).collect();
        roundtrip(&dense);
        let sparse: Vec<u32> = (0..200).map(|i| i * 21_000).collect();
        roundtrip(&sparse);
    }

    #[test]
    fn stale_paths_sees_edits_made_while_no_daemon_ran() {
        let dir = std::env::temp_dir().join(format!("scant-stale-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("same.txt"), "unchanged content here").unwrap();
        fs::write(dir.join("edit.txt"), "before edit text").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2300));
        build(&dir).unwrap();
        let index = Index::load_root(&dir).unwrap();
        assert!(index.stale_paths().is_empty());
        std::thread::sleep(std::time::Duration::from_millis(50));
        fs::write(dir.join("edit.txt"), "after edit text, longer now").unwrap();
        fs::write(dir.join("new.txt"), "brand new file").unwrap();
        let mut stale = index.stale_paths();
        stale.sort();
        assert_eq!(stale, vec!["edit.txt".to_string(), "new.txt".to_string()]);
        let _ = fs::remove_dir_all(&dir);
    }
}
