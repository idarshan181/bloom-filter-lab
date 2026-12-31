//! Pure Bloom filter: sizing, SHA-256 double hashing, bit storage. No I/O.

use sha2::{Digest, Sha256};

pub struct Hashes {
    pub digest: [u8; 32],
    pub h1: u64,
    pub h2: u64,
}

impl Hashes {
    pub fn from_digest(digest: [u8; 32]) -> Self {
        let h1 = u64::from_be_bytes(digest[0..8].try_into().unwrap());
        let h2 = u64::from_be_bytes(digest[8..16].try_into().unwrap());
        // h2 = 0 would make all k positions identical.
        Hashes {
            digest,
            h1,
            h2: if h2 == 0 { 1 } else { h2 },
        }
    }
}

#[derive(serde::Serialize, Debug)]
pub struct Insert {
    pub positions: Vec<u64>,
    pub previous: Vec<u8>,
    pub now: Vec<u8>,
}

pub struct Check {
    pub hashes: Hashes,
    pub positions: Vec<u64>,
    pub values: Vec<u8>,
    pub first_zero_index: Option<usize>,
}

pub struct BloomFilter {
    n: u64,
    p: f64,
    m: u64,
    k: u32,
    words: Vec<u64>,
    bits_set: u64,
}

impl BloomFilter {
    pub fn new(n: u64, p: f64) -> Self {
        let ln2 = std::f64::consts::LN_2;
        let m = ((-(n as f64) * p.ln() / (ln2 * ln2)).ceil() as u64).max(1);
        let k = (((m as f64 / n as f64) * ln2).round() as u32).max(1);
        BloomFilter {
            n,
            p,
            m,
            k,
            words: vec![0; m.div_ceil(64) as usize],
            bits_set: 0,
        }
    }
    pub fn hashes(name: &str) -> Hashes {
        Hashes::from_digest(Sha256::digest(name.as_bytes()).into())
    }
    pub fn positions_from(&self, h1: u64, h2: u64) -> Vec<u64> {
        // u128 so h1 + i*h2 cannot wrap before the modulo.
        (0..self.k as u128)
            .map(|i| ((h1 as u128 + i * h2 as u128) % self.m as u128) as u64)
            .collect()
    }
    pub fn positions(&self, name: &str) -> Vec<u64> {
        let h = Self::hashes(name);
        self.positions_from(h.h1, h.h2)
    }
    pub fn get(&self, pos: u64) -> bool {
        self.words[(pos / 64) as usize] >> (pos % 64) & 1 == 1
    }

    pub fn insert(&mut self, name: &str) -> Insert {
        let positions = self.positions(name);
        let previous: Vec<u8> = positions.iter().map(|&p| self.get(p) as u8).collect();
        // Set after reading, and count a flip only when the bit is still 0 (positions may repeat).
        for &p in &positions {
            let (w, bit) = ((p / 64) as usize, 1u64 << (p % 64));
            if self.words[w] & bit == 0 {
                self.words[w] |= bit;
                self.bits_set += 1;
            }
        }
        let now = positions.iter().map(|&p| self.get(p) as u8).collect();
        Insert {
            positions,
            previous,
            now,
        }
    }

    pub fn check(&self, name: &str) -> Check {
        let hashes = Self::hashes(name);
        let positions = self.positions_from(hashes.h1, hashes.h2);
        let values: Vec<u8> = positions.iter().map(|&p| self.get(p) as u8).collect();
        let first_zero_index = values.iter().position(|&v| v == 0);
        Check {
            hashes,
            positions,
            values,
            first_zero_index,
        }
    }

    /// Bit `offset + j` goes to byte `j / 8`, bit `j % 8` (LSB first); offset and limit are clamped into the filter.
    pub fn window(&self, offset: u64, limit: u64) -> (u64, u64, Vec<u8>) {
        let offset = offset.min(self.m - 1);
        let limit = limit.min(self.m - offset);
        let mut bytes = vec![0u8; limit.div_ceil(8) as usize];
        for j in 0..limit {
            if self.get(offset + j) {
                bytes[(j / 8) as usize] |= 1 << (j % 8);
            }
        }
        (offset, limit, bytes)
    }
    pub fn n(&self) -> u64 {
        self.n
    }
    pub fn p(&self) -> f64 {
        self.p
    }
    pub fn bits_set(&self) -> u64 {
        self.bits_set
    }
    pub fn occupancy_percent(&self) -> f64 {
        self.bits_set as f64 / self.m as f64 * 100.0
    }
    pub fn m(&self) -> u64 {
        self.m
    }
    pub fn k(&self) -> u32 {
        self.k
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizing_for_one_million_at_one_percent() {
        let f = BloomFilter::new(1_000_000, 0.01);
        assert_eq!(f.m(), 9_585_059);
        assert_eq!(f.k(), 7);
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn user_000001_hashes_and_positions() {
        let h = BloomFilter::hashes("user_000001");
        assert_eq!(
            hex(&h.digest),
            "c284b4f08f57ee7cf516800050163bf1ee1ddac116c61b84ae09cd5d372147c9"
        );
        assert_eq!(h.h1, 14016526885573881468);
        assert_eq!(h.h2, 17660443727611968497);
        let f = BloomFilter::new(1_000_000, 0.01);
        assert_eq!(
            f.positions("user_000001"),
            [6893257, 3761804, 630351, 7083957, 3952504, 821051, 7274657]
        );
    }

    #[test]
    fn hello_positions() {
        let f = BloomFilter::new(1_000_000, 0.01);
        assert_eq!(
            f.positions("hello"),
            [
                5348415, 8493974, 2054474, 5200033, 8345592, 1906092, 5051651
            ]
        );
    }

    #[test]
    fn max_hashes_do_not_overflow() {
        let f = BloomFilter::new(1_000_000, 0.01);
        assert_eq!(
            f.positions_from(u64::MAX, u64::MAX),
            [
                8404851, 7224643, 6044435, 4864227, 3684019, 2503811, 1323603
            ]
        );
    }

    #[test]
    fn zero_h2_becomes_one() {
        let h = Hashes::from_digest([0; 32]);
        assert_eq!((h.h1, h.h2), (0, 1));
    }

    use rand::{RngExt, SeedableRng, rngs::StdRng};

    fn random_names(count: usize) -> Vec<String> {
        let mut rng = StdRng::seed_from_u64(42);
        (0..count)
            .map(|_| format!("rnd_{}", rng.random::<u64>()))
            .collect()
    }

    #[test]
    fn inserted_names_always_check_as_maybe() {
        let mut f = BloomFilter::new(1_000_000, 0.01);
        let names = random_names(10_000);
        for n in &names {
            f.insert(n);
        }
        for n in &names {
            let c = f.check(n);
            assert_eq!(c.first_zero_index, None, "{n}");
            assert!(c.values.iter().all(|&v| v == 1));
        }
    }

    #[test]
    fn bits_set_equals_full_popcount() {
        let mut f = BloomFilter::new(1_000_000, 0.01);
        let mut flips = 0;
        for n in random_names(10_000) {
            let r = f.insert(&n);
            flips += r
                .previous
                .iter()
                .zip(&r.now)
                .filter(|(a, b)| a != b)
                .count() as u64;
        }
        let popcount: u64 = f.words.iter().map(|w| w.count_ones() as u64).sum();
        assert_eq!(f.bits_set(), popcount);
        assert_eq!(f.bits_set(), flips);
    }

    #[test]
    fn check_on_empty_filter_reports_first_zero() {
        let c = BloomFilter::new(1_000, 0.01).check("hello");
        assert_eq!(c.first_zero_index, Some(0));
        assert!(c.values.iter().all(|&v| v == 0));
    }

    #[test]
    fn window_packs_lsb_first_and_clamps() {
        let mut f = BloomFilter::new(1_000_000, 0.01);
        for pos in [0u64, 9, 15_999] {
            f.words[(pos / 64) as usize] |= 1 << (pos % 64);
        }
        let (off, lim, bytes) = f.window(0, 16_000);
        assert_eq!((off, lim, bytes.len()), (0, 16_000, 2_000));
        assert_eq!(bytes[0], 0b0000_0001);
        assert_eq!(bytes[1], 0b0000_0010);
        assert_eq!(bytes[1999], 0b1000_0000);
        assert_eq!(bytes.iter().map(|b| b.count_ones()).sum::<u32>(), 3);

        let (off, lim, bytes) = f.window(9_585_059 - 10, 100);
        assert_eq!((off, lim, bytes.len()), (9_585_049, 10, 2));
        let (off, lim, _) = f.window(u64::MAX, 100);
        assert_eq!((off, lim), (9_585_058, 1));
    }

    #[test]
    fn false_positive_rate_is_about_one_percent() {
        let mut f = BloomFilter::new(1_000_000, 0.01);
        for i in 1..=1_000_000u32 {
            f.insert(&format!("user_{i:06}"));
        }
        let fps = (0..100_000)
            .filter(|i| f.check(&format!("absent_{i}")).first_zero_index.is_none())
            .count();
        let rate = fps as f64 / 100_000.0;
        assert!((0.007..=0.013).contains(&rate), "rate {rate}");
    }
}
