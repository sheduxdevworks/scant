//! Per-file trigram signatures. Each one is a one-hash Bloom filter whose
//! size is picked from the number of distinct trigrams in the file, so small
//! files stay small and big files do not fill up. Filters of the same size are
//! stored bit-sliced, one row per bit across all files of that size, so a query
//! reads one row per trigram instead of every filter.

/// Smallest and largest filter, as powers of two (256 and 65536 bits).
pub const MIN_BITS: u32 = 8;
pub const MAX_BITS: u32 = 16;
pub const CLASSES: usize = (MAX_BITS - MIN_BITS + 1) as usize;
const SCRATCH_WORDS: usize = 1 << (MAX_BITS - 6);
const HASH_MUL: u32 = 0x9E37_79B1;
/// Filter bits per distinct trigram, as a fraction. 3/2 keeps a one-hash
/// filter at most about 49 percent full.
const BITS_NUM: usize = 3;
const BITS_DEN: usize = 2;

/// ASCII lowercase as a table, so the hot loop has no branches.
const FOLD: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = (i as u8).to_ascii_lowercase();
        i += 1;
    }
    t
};

/// 16 bit hash of a case folded trigram packed little endian into 24 bits.
fn hash(packed: u32) -> u32 {
    packed.wrapping_mul(HASH_MUL) >> 16
}

fn pack(a: u8, b: u8, c: u8) -> u32 {
    u32::from(FOLD[a as usize])
        | u32::from(FOLD[b as usize]) << 8
        | u32::from(FOLD[c as usize]) << 16
}

/// The filter row a trigram hash lands on in a filter of 2^bits bits.
pub fn row(hash: u32, bits: u32) -> usize {
    (hash >> (MAX_BITS - bits)) as usize
}

/// Distinct trigram hashes of a literal that is already ASCII lowercased.
pub fn literal_hashes(lit: &[u8]) -> Vec<u32> {
    let mut out: Vec<u32> = lit
        .windows(3)
        .map(|w| hash(pack(w[0], w[1], w[2])))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sig {
    pub bits: u8,
    pub words: Vec<u64>,
}

impl Sig {
    pub fn class(&self) -> usize {
        (u32::from(self.bits) - MIN_BITS) as usize
    }

    /// False only when the file cannot contain every one of these trigram hashes.
    pub fn may_hold(&self, hashes: &[u32]) -> bool {
        hashes.iter().all(|&h| {
            let r = row(h, u32::from(self.bits));
            self.words[r >> 6] & (1 << (r & 63)) != 0
        })
    }
}

/// Reusable scratch space for signing files on one thread.
pub struct Signer {
    scratch: Vec<u64>,
}

impl Default for Signer {
    fn default() -> Self {
        Signer {
            scratch: vec![0; SCRATCH_WORDS],
        }
    }
}

impl Signer {
    /// Every trigram of the data, newlines included, so a filter is a superset
    /// of what any line or multiline match can need.
    pub fn sign(&mut self, data: &[u8]) -> Sig {
        let s = &mut self.scratch;
        // Fold a block into a buffer, then hash every 3 byte window of it as an
        // unaligned little endian load. The windows do not depend on each other.
        const BLOCK: usize = 4096;
        let mut buf = [0u8; BLOCK + 4];
        let mut start = 0;
        while start + 2 < data.len() {
            let end = (start + BLOCK + 2).min(data.len());
            let n = end - start;
            for (d, &b) in buf.iter_mut().zip(&data[start..end]) {
                *d = FOLD[b as usize];
            }
            for i in 0..n - 2 {
                let w = u32::from_le_bytes([buf[i], buf[i + 1], buf[i + 2], 0]);
                let h = hash(w) as usize;
                s[h >> 6] |= 1 << (h & 63);
            }
            start += BLOCK;
        }
        let distinct: usize = s.iter().map(|w| w.count_ones() as usize).sum();
        let mut bits = MIN_BITS;
        while bits < MAX_BITS && (1usize << bits) * BITS_DEN < distinct * BITS_NUM {
            bits += 1;
        }
        let mut words = vec![0u64; (1usize << bits) / 64];
        for (wi, slot) in s.iter_mut().enumerate() {
            let mut v = std::mem::take(slot);
            while v != 0 {
                let r = row(((wi << 6) | v.trailing_zeros() as usize) as u32, bits);
                words[r >> 6] |= 1 << (r & 63);
                v &= v - 1;
            }
        }
        Sig {
            bits: bits as u8,
            words,
        }
    }
}

/// In place transpose of a 64 by 64 bit matrix: afterwards bit c of a[r] is
/// what bit r of a[c] was.
pub fn transpose64(a: &mut [u64; 64]) {
    let mut j = 32;
    let mut m: u64 = 0x0000_0000_FFFF_FFFF;
    while j != 0 {
        let mut k = 0;
        while k < 64 {
            let t = ((a[k] >> j) ^ a[k + j]) & m;
            a[k] ^= t << j;
            a[k + j] ^= t;
            k = (k + j + 1) & !j;
        }
        j >>= 1;
        m ^= m << j;
    }
}

/// Bit-sliced rows for one filter size: rows * words u64, row major, where
/// bit (slot % 64) of word (slot / 64) in row r is bit r of that file's filter.
pub fn slice(bits: u32, sigs: &[&Sig]) -> Vec<u64> {
    let rows = 1usize << bits;
    let words = sigs.len().div_ceil(64);
    let mut out = vec![0u64; rows * words];
    let mut block = [0u64; 64];
    for (g, group) in sigs.chunks(64).enumerate() {
        for wi in 0..rows / 64 {
            for (i, b) in block.iter_mut().enumerate() {
                *b = group.get(i).map_or(0, |s| s.words[wi]);
            }
            transpose64(&mut block);
            for (r, &v) in block.iter().enumerate() {
                out[(wi * 64 + r) * words + g] = v;
            }
        }
    }
    out
}

/// Inverse of slice: the filter of every slot.
pub fn unslice(bits: u32, count: usize, rows_data: &[u64]) -> Vec<Sig> {
    let rows = 1usize << bits;
    let words = count.div_ceil(64);
    let mut out: Vec<Sig> = (0..count)
        .map(|_| Sig {
            bits: bits as u8,
            words: vec![0; rows / 64],
        })
        .collect();
    let mut block = [0u64; 64];
    for g in 0..words {
        for wi in 0..rows / 64 {
            for (r, b) in block.iter_mut().enumerate() {
                *b = rows_data[(wi * 64 + r) * words + g];
            }
            transpose64(&mut block);
            for (i, &v) in block.iter().enumerate() {
                if let Some(s) = out.get_mut(g * 64 + i) {
                    s.words[wi] = v;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    #[test]
    fn literal_in_data_is_never_ruled_out() {
        let mut rng = Rng(11);
        let mut s = Signer::default();
        for round in 0..400 {
            let len = (rng.next() % 9000) as usize + 3;
            let data: Vec<u8> = (0..len)
                .map(|_| match rng.next() % 4 {
                    0 => b"aAbBkKsS_\n"[(rng.next() % 10) as usize],
                    1 => (rng.next() % 256) as u8,
                    _ => (rng.next() % 26) as u8 + if round % 2 == 0 { b'a' } else { b'A' },
                })
                .collect();
            let sig = s.sign(&data);
            for _ in 0..20 {
                let a = (rng.next() as usize) % (len - 2);
                let b = (a + 3 + (rng.next() as usize) % 40).min(len);
                let lit = data[a..b].to_ascii_lowercase();
                assert!(sig.may_hold(&literal_hashes(&lit)), "round {round}");
            }
        }
    }

    #[test]
    fn transpose_moves_bits() {
        let mut rng = Rng(7);
        let orig: [u64; 64] = std::array::from_fn(|_| rng.next());
        let mut t = orig;
        transpose64(&mut t);
        for (r, row) in t.iter().enumerate() {
            for (c, col) in orig.iter().enumerate() {
                assert_eq!((row >> c) & 1, (col >> r) & 1, "r {r} c {c}");
            }
        }
    }

    #[test]
    fn slice_roundtrip() {
        let mut rng = Rng(99);
        let sigs: Vec<Sig> = (0..150)
            .map(|_| Sig {
                bits: 9,
                words: (0..8).map(|_| rng.next()).collect(),
            })
            .collect();
        let refs: Vec<&Sig> = sigs.iter().collect();
        let rows = slice(9, &refs);
        assert_eq!(unslice(9, sigs.len(), &rows), sigs);
    }

    #[test]
    fn filter_size_follows_distinct_trigrams() {
        let mut s = Signer::default();
        assert_eq!(s.sign(b"tiny").bits, MIN_BITS as u8);
        let mut rng = Rng(3);
        let big: Vec<u8> = (0..200_000).map(|_| (rng.next() % 90 + 32) as u8).collect();
        assert_eq!(s.sign(&big).bits, MAX_BITS as u8);
        // The scratch space is clean again after each file.
        assert_eq!(s.sign(b"tiny").bits, MIN_BITS as u8);
    }
}
