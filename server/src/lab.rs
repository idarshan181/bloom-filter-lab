//! BloomLab holds every rule from the brief: init phases, the not-ready gate, search, metrics, demos.

use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use rand::RngExt;
use rand::rngs::StdRng;
use serde::Serialize;

use crate::filter::{BloomFilter, Insert};
use crate::store::{Inserted, UsernameStore};

pub struct Config {
    pub expected_elements: u64,
    pub false_positive_rate: f64,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Checking,
    Seeding,
    Building,
    Ready,
    Error,
}

#[derive(Serialize, Clone, Debug)]
pub struct InitStatus {
    pub phase: Phase,
    pub message: String,
    pub progress_current: u64,
    pub progress_total: u64,
    pub ready: bool,
}

#[derive(Debug)]
pub enum LabError {
    NotReady,
    Duplicate,
    NotFound,
    Store(anyhow::Error),
}

impl From<anyhow::Error> for LabError {
    fn from(e: anyhow::Error) -> Self {
        LabError::Store(e)
    }
}

#[derive(Serialize, Debug)]
pub struct FalsePositive {
    pub username: String,
    pub attempts: u32,
}

#[derive(Serialize, Debug)]
pub struct Benchmark {
    pub direct_db_avg_ms: f64,
    pub bloom_path_avg_ms: f64,
}

pub struct BitWindow {
    pub offset: u64,
    pub limit: u64,
    pub total_bits: u64,
    pub bytes: Vec<u8>,
}

const BUILD_PAGE: i64 = 50_000;
pub const MAX_PROBE_ATTEMPTS: u32 = 5_000;
fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Available,
    Taken,
    FalsePositive,
}

pub const SEARCH_SQL: &str = "SELECT 1 FROM usernames WHERE username = $1 LIMIT 1";

#[derive(Serialize, Debug)]
pub struct SearchResult {
    pub username: String,
    pub digest_hex: String,
    pub h1: u64,
    pub h2: u64,
    pub positions: Vec<u64>,
    pub values: Vec<u8>,
    pub first_zero_index: Option<usize>,
    pub db_queried: bool,
    pub db_found: bool,
    pub result: Verdict,
    pub bloom_ms: f64,
    pub db_ms: f64,
    pub sql: Option<&'static str>,
}

#[derive(Serialize, Debug)]
pub struct FilterStats {
    pub n: u64,
    pub p: f64,
    pub m: u64,
    pub k: u32,
    pub bits_set: u64,
    pub occupancy_percent: f64,
}

#[derive(Serialize, Debug, Default, Clone)]
pub struct MetricsStats {
    pub total_lookups: u64,
    pub db_queries: u64,
    pub db_skipped: u64,
    pub false_positives: u64,
    pub avg_bloom_ms: f64,
    pub avg_db_ms: f64,
}

#[derive(Serialize, Debug)]
pub struct Stats {
    pub database_count: u64,
    pub filter: FilterStats,
    pub metrics: MetricsStats,
}

/// Raw counters; averages are derived on read so they are always exact running means.
#[derive(Default)]
struct Metrics {
    total: u64,
    db_queries: u64,
    false_positives: u64,
    bloom_ms_sum: f64,
    db_ms_sum: f64,
}

struct State {
    status: InitStatus,
    filter: Option<BloomFilter>,
    database_count: u64,
}

pub struct BloomLab {
    store: Arc<dyn UsernameStore>,
    cfg: Config,
    state: RwLock<State>,
    metrics: Mutex<Metrics>,
    rng: Mutex<StdRng>,
}

impl BloomLab {
    pub fn new(store: Arc<dyn UsernameStore>, cfg: Config, rng: StdRng) -> Self {
        let status = InitStatus {
            phase: Phase::Checking,
            message: "Checking username dataset…".into(),
            progress_current: 0,
            progress_total: 0,
            ready: false,
        };
        BloomLab {
            store,
            cfg,
            state: RwLock::new(State {
                status,
                filter: None,
                database_count: 0,
            }),
            metrics: Mutex::new(Metrics::default()),
            rng: Mutex::new(rng),
        }
    }

    /// checking -> (seeding) -> building -> ready, or error. Never panics; failures land in `init_status`.
    pub async fn init(&self) {
        if let Err(e) = self.run_init().await {
            tracing::error!("init failed: {e:#}");
            self.set_status(Phase::Error, e.to_string(), 0, 0);
        }
    }

    async fn run_init(&self) -> anyhow::Result<()> {
        self.store.prepare().await?;
        let target = self.cfg.expected_elements;
        if self.store.count().await? < target {
            self.set_status(
                Phase::Seeding,
                format!("Seeding usernames (0 / {target})…"),
                0,
                target,
            );
            self.store
                .seed(target, &|done| {
                    self.set_status(
                        Phase::Seeding,
                        format!("Seeding usernames ({done} / {target})…"),
                        done,
                        target,
                    )
                })
                .await?;
        }

        let rows = self.store.count().await?;
        let building = format!("Building Bloom filter from {rows} records…");
        self.set_status(Phase::Building, building.clone(), 0, rows);
        // Sized for the larger of the table and the expected size, so the false-positive rate holds.
        let mut filter = BloomFilter::new(rows.max(target).max(1), self.cfg.false_positive_rate);
        let (mut after_id, mut done) = (0, 0u64);
        loop {
            let page = self.store.page(after_id, BUILD_PAGE).await?;
            let Some(&(last_id, _)) = page.last() else {
                break;
            };
            for (_, name) in &page {
                filter.insert(name);
            }
            after_id = last_id;
            done += page.len() as u64;
            self.set_status(Phase::Building, building.clone(), done, rows);
        }

        let mut g = self.state.write().unwrap();
        g.filter = Some(filter);
        g.database_count = rows;
        g.status = InitStatus {
            phase: Phase::Ready,
            message: "Ready".into(),
            progress_current: done,
            progress_total: done,
            ready: true,
        };
        Ok(())
    }

    fn set_status(&self, phase: Phase, message: String, current: u64, total: u64) {
        self.state.write().unwrap().status = InitStatus {
            phase,
            message,
            progress_current: current,
            progress_total: total,
            ready: false,
        };
    }

    pub fn init_status(&self) -> InitStatus {
        self.state.read().unwrap().status.clone()
    }

    /// Answers from memory only: `database_count` is cached (a COUNT(*) on 1M rows would miss the 5 ms target).
    pub async fn stats(&self) -> Result<Stats, LabError> {
        let (database_count, filter) = {
            let g = self.state.read().unwrap();
            let f = g.filter.as_ref().ok_or(LabError::NotReady)?;
            let filter = FilterStats {
                n: f.n(),
                p: f.p(),
                m: f.m(),
                k: f.k(),
                bits_set: f.bits_set(),
                occupancy_percent: f.occupancy_percent(),
            };
            (g.database_count, filter)
        };
        let m = self.metrics.lock().unwrap();
        let mean = |sum: f64, n: u64| if n == 0 { 0.0 } else { sum / n as f64 };
        let metrics = MetricsStats {
            total_lookups: m.total,
            db_queries: m.db_queries,
            db_skipped: m.total - m.db_queries,
            false_positives: m.false_positives,
            avg_bloom_ms: mean(m.bloom_ms_sum, m.total),
            avg_db_ms: mean(m.db_ms_sum, m.db_queries),
        };
        Ok(Stats {
            database_count,
            filter,
            metrics,
        })
    }

    pub async fn search(&self, name: &str) -> Result<SearchResult, LabError> {
        // The read lock is released before the store is awaited.
        let (check, bloom_ms) = self.with_filter(|f| {
            let start = Instant::now();
            let check = f.check(name);
            (check, ms_since(start))
        })?;

        // One 0 bit proves absence; only an all-ones pattern needs the database.
        let db_queried = check.first_zero_index.is_none();
        let (mut db_found, mut db_ms) = (false, 0.0);
        if db_queried {
            let start = Instant::now();
            db_found = self.store.exists(name).await?;
            db_ms = ms_since(start);
        }
        let result = match (db_queried, db_found) {
            (false, _) => Verdict::Available,
            (true, true) => Verdict::Taken,
            (true, false) => Verdict::FalsePositive,
        };

        {
            let mut m = self.metrics.lock().unwrap();
            m.total += 1;
            m.bloom_ms_sum += bloom_ms;
            if db_queried {
                m.db_queries += 1;
                m.db_ms_sum += db_ms;
            }
            if result == Verdict::FalsePositive {
                m.false_positives += 1;
            }
        }

        Ok(SearchResult {
            username: name.to_string(),
            digest_hex: check
                .hashes
                .digest
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            h1: check.hashes.h1,
            h2: check.hashes.h2,
            positions: check.positions,
            values: check.values,
            first_zero_index: check.first_zero_index,
            db_queried,
            db_found,
            result,
            bloom_ms,
            db_ms,
            sql: db_queried.then_some(SEARCH_SQL),
        })
    }

    pub async fn insert(&self, name: &str) -> Result<Insert, LabError> {
        self.ensure_ready()?;
        // Database first: if it fails or says duplicate, the filter must not change.
        if self.store.insert(name).await? == Inserted::Duplicate {
            return Err(LabError::Duplicate);
        }
        let mut g = self.state.write().unwrap();
        g.database_count += 1;
        Ok(g.filter.as_mut().ok_or(LabError::NotReady)?.insert(name))
    }

    /// Probes the filter directly (not `search`), so the demo does not inflate the lookup counters.
    pub async fn find_false_positive(&self) -> Result<FalsePositive, LabError> {
        for attempts in 1..=MAX_PROBE_ATTEMPTS {
            let name = format!("fp_probe_{}", self.random_string(12));
            if self.filter_says_maybe(&name)? && !self.store.exists(&name).await? {
                return Ok(FalsePositive {
                    username: name,
                    attempts,
                });
            }
        }
        Err(LabError::NotFound)
    }

    /// Random id in the id range instead of ORDER BY random(), which would scan 1M rows.
    pub async fn random_existing(&self) -> Result<String, LabError> {
        self.ensure_ready()?;
        let (lo, hi) = self.store.id_range().await?.ok_or(LabError::NotFound)?;
        let id = self.rng.lock().unwrap().random_range(lo..=hi);
        self.store
            .name_at_or_after(id)
            .await?
            .ok_or(LabError::NotFound)
    }

    pub fn random_absent(&self) -> Result<String, LabError> {
        for _ in 0..MAX_PROBE_ATTEMPTS {
            let name = format!("absent_{}", self.random_string(16));
            if !self.filter_says_maybe(&name)? {
                return Ok(name);
            }
        }
        Err(LabError::NotFound)
    }

    pub async fn benchmark(&self, name: &str, iterations: u32) -> Result<Benchmark, LabError> {
        self.ensure_ready()?;
        let avg_ms = |start: Instant| ms_since(start) / iterations as f64;

        let start = Instant::now();
        for _ in 0..iterations {
            self.store.exists(name).await?;
        }
        let direct_db_avg_ms = avg_ms(start);

        // Same decision `search` makes: ask the database only when the filter says maybe.
        let start = Instant::now();
        for _ in 0..iterations {
            if self.filter_says_maybe(name)? {
                self.store.exists(name).await?;
            }
        }
        Ok(Benchmark {
            direct_db_avg_ms,
            bloom_path_avg_ms: avg_ms(start),
        })
    }

    /// Runs `f` on the filter under the read lock, or returns `NotReady` before init finishes.
    fn with_filter<R>(&self, f: impl FnOnce(&BloomFilter) -> R) -> Result<R, LabError> {
        let g = self.state.read().unwrap();
        g.filter.as_ref().map(f).ok_or(LabError::NotReady)
    }

    fn ensure_ready(&self) -> Result<(), LabError> {
        self.with_filter(|_| ())
    }

    fn filter_says_maybe(&self, name: &str) -> Result<bool, LabError> {
        self.with_filter(|f| f.check(name).first_zero_index.is_none())
    }

    fn random_string(&self, len: usize) -> String {
        let mut rng = self.rng.lock().unwrap();
        (0..len)
            .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
            .collect()
    }

    pub fn bits(&self, offset: u64, limit: u64) -> Result<BitWindow, LabError> {
        self.with_filter(|f| {
            let (offset, limit, bytes) = f.window(offset, limit);
            BitWindow {
                offset,
                limit,
                total_bits: f.m(),
                bytes,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemStore;
    use rand::SeedableRng;
    use std::time::Duration;

    fn lab(store: MemStore, expected: u64) -> Arc<BloomLab> {
        Arc::new(BloomLab::new(
            Arc::new(store),
            Config {
                expected_elements: expected,
                false_positive_rate: 0.01,
            },
            StdRng::seed_from_u64(7),
        ))
    }

    #[tokio::test]
    async fn init_runs_checking_seeding_building_ready() {
        let lab = lab(MemStore::new().with_delay(Duration::from_millis(30)), 1_000);
        let task = tokio::spawn({
            let lab = lab.clone();
            async move { lab.init().await }
        });
        let mut seen: Vec<InitStatus> = vec![];
        while !task.is_finished() {
            let s = lab.init_status();
            if seen.last().map(|l| l.phase) != Some(s.phase) {
                seen.push(s);
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        task.await.unwrap();
        seen.push(lab.init_status());
        let phases: Vec<Phase> = seen.iter().map(|s| s.phase).collect();
        assert_eq!(
            phases,
            [
                Phase::Checking,
                Phase::Seeding,
                Phase::Building,
                Phase::Ready
            ]
        );
        assert_eq!(seen[0].message, "Checking username dataset…");
        assert_eq!(seen[1].message, "Seeding usernames (0 / 1000)…");
        assert_eq!(seen[1].progress_total, 1_000);
        assert_eq!(seen[2].message, "Building Bloom filter from 1000 records…");
        assert_eq!(seen[2].progress_total, 1_000);
        let done = &seen[3];
        assert!(done.ready);
        assert_eq!((done.progress_current, done.progress_total), (1_000, 1_000));
    }

    #[tokio::test]
    async fn failing_store_ends_in_error_with_its_message() {
        let lab = lab(MemStore::failing("boom"), 1_000);
        lab.init().await;
        let s = lab.init_status();
        assert_eq!(s.phase, Phase::Error);
        assert!(s.message.contains("boom"), "{}", s.message);
        assert!(!s.ready);
    }

    #[tokio::test]
    async fn failing_prepare_ends_in_error_before_any_other_store_call() {
        let lab = lab(MemStore::failing_prepare("no schema"), 1_000);
        lab.init().await;
        let s = lab.init_status();
        assert_eq!(s.phase, Phase::Error);
        assert!(s.message.contains("no schema"), "{}", s.message);
        assert!(!s.ready);
    }

    #[tokio::test]
    async fn calls_before_ready_return_not_ready() {
        let lab = lab(MemStore::new(), 1_000);
        assert!(matches!(lab.bits(0, 10), Err(LabError::NotReady)));
        assert!(matches!(lab.stats().await, Err(LabError::NotReady)));
        assert!(matches!(lab.search("x").await, Err(LabError::NotReady)));
        assert!(matches!(lab.insert("x").await, Err(LabError::NotReady)));
        assert!(matches!(
            lab.find_false_positive().await,
            Err(LabError::NotReady)
        ));
        assert!(matches!(
            lab.random_existing().await,
            Err(LabError::NotReady)
        ));
        assert!(matches!(lab.random_absent(), Err(LabError::NotReady)));
        assert!(matches!(
            lab.benchmark("x", 1).await,
            Err(LabError::NotReady)
        ));
        lab.init().await;
        assert!(lab.bits(0, 10).is_ok());
        assert!(lab.stats().await.is_ok());
    }

    async fn ready_lab(store: MemStore) -> Arc<BloomLab> {
        let lab = lab(store, 1_000);
        lab.init().await;
        lab
    }

    #[tokio::test]
    async fn searching_an_absent_name_skips_the_database() {
        let lab = ready_lab(MemStore::new()).await;
        let r = lab.search("definitely_not_here").await.unwrap();
        assert_eq!(r.result, Verdict::Available);
        assert!(!r.db_queried && !r.db_found);
        assert!(r.first_zero_index.is_some());
        assert_eq!(r.sql, None);
        assert_eq!(r.positions.len(), 7);
        let m = lab.stats().await.unwrap().metrics;
        assert_eq!((m.total_lookups, m.db_queries, m.db_skipped), (1, 0, 1));
    }

    #[tokio::test]
    async fn searching_a_seeded_name_queries_the_database() {
        let lab = ready_lab(MemStore::new()).await;
        let r = lab.search("user_000001").await.unwrap();
        assert_eq!(r.result, Verdict::Taken);
        assert!(r.db_queried && r.db_found);
        assert_eq!(r.first_zero_index, None);
        assert_eq!(
            r.sql,
            Some("SELECT 1 FROM usernames WHERE username = $1 LIMIT 1")
        );
        assert_eq!(
            r.digest_hex,
            "c284b4f08f57ee7cf516800050163bf1ee1ddac116c61b84ae09cd5d372147c9"
        );
        assert_eq!((r.h1, r.h2), (14016526885573881468, 17660443727611968497));
        let m = lab.stats().await.unwrap().metrics;
        assert_eq!((m.total_lookups, m.db_queries, m.db_skipped), (1, 1, 0));
    }

    #[tokio::test]
    async fn filter_maybe_but_database_no_is_a_false_positive() {
        // 10 names in a 15-bit filter (p = 0.5): absent names collide quickly.
        let lab = Arc::new(BloomLab::new(
            Arc::new(MemStore::new()),
            Config {
                expected_elements: 10,
                false_positive_rate: 0.5,
            },
            StdRng::seed_from_u64(7),
        ));
        lab.init().await;
        for i in 0..1_000 {
            let r = lab.search(&format!("absent_{i}")).await.unwrap();
            if r.result == Verdict::FalsePositive {
                assert!(r.db_queried && !r.db_found);
                assert_eq!(lab.stats().await.unwrap().metrics.false_positives, 1);
                return;
            }
        }
        panic!("no false positive in 1000 tries");
    }

    #[tokio::test]
    async fn insert_reports_flips_and_rejects_duplicates() {
        let lab = ready_lab(MemStore::new()).await;
        let before = lab.stats().await.unwrap().filter.bits_set;
        let r = lab.insert("brand_new_name").await.unwrap();
        assert_eq!(r.now, vec![1; 7]);
        let flips = r.previous.iter().filter(|&&v| v == 0).count() as u64;
        assert!(flips >= 1);
        let after = lab.stats().await.unwrap();
        assert_eq!(after.filter.bits_set, before + flips);
        assert_eq!(after.database_count, 1_001);

        assert!(matches!(
            lab.insert("user_000001").await,
            Err(LabError::Duplicate)
        ));
        assert_eq!(
            lab.stats().await.unwrap().filter.bits_set,
            after.filter.bits_set
        );
        assert!(lab.search("brand_new_name").await.unwrap().result == Verdict::Taken);
    }

    #[tokio::test]
    async fn averages_are_running_means_and_db_time_counts_only_queried_searches() {
        let lab = ready_lab(MemStore::new().with_delay(Duration::from_millis(5))).await;
        let a = lab.search("definitely_not_here").await.unwrap();
        let m = lab.stats().await.unwrap().metrics;
        assert_eq!(m.avg_db_ms, 0.0);
        assert!((m.avg_bloom_ms - a.bloom_ms).abs() < 1e-9);

        let t = lab.search("user_000001").await.unwrap();
        assert!(t.db_ms >= 5.0, "db_ms {}", t.db_ms);
        let m = lab.stats().await.unwrap().metrics;
        assert!((m.avg_bloom_ms - (a.bloom_ms + t.bloom_ms) / 2.0).abs() < 1e-9);
        assert!((m.avg_db_ms - t.db_ms).abs() < 1e-9);
    }

    /// 100 seeded names in a 145-bit, k = 1 filter: about half of all absent names collide.
    async fn tiny_lab() -> Arc<BloomLab> {
        let lab = Arc::new(BloomLab::new(
            Arc::new(MemStore::new()),
            Config {
                expected_elements: 100,
                false_positive_rate: 0.5,
            },
            StdRng::seed_from_u64(7),
        ));
        lab.init().await;
        lab
    }

    #[tokio::test]
    async fn find_false_positive_returns_a_name_the_filter_likes_and_the_store_lacks() {
        let lab = tiny_lab().await;
        let fp = lab.find_false_positive().await.unwrap();
        assert!(fp.attempts >= 1);
        assert!(fp.username.starts_with("fp_probe_") && fp.username.len() == 9 + 12);
        let r = lab.search(&fp.username).await.unwrap();
        assert_eq!(r.result, Verdict::FalsePositive);
        // The probe itself must not count as a lookup.
        assert_eq!(lab.stats().await.unwrap().metrics.total_lookups, 1);
    }

    #[tokio::test]
    async fn find_false_positive_gives_up_on_an_empty_filter() {
        let lab = lab(MemStore::new(), 0);
        lab.init().await;
        assert!(matches!(
            lab.find_false_positive().await,
            Err(LabError::NotFound)
        ));
    }

    #[tokio::test]
    async fn random_absent_always_has_a_zero_bit() {
        let lab = tiny_lab().await;
        for _ in 0..200 {
            let name = lab.random_absent().unwrap();
            assert!(
                name.starts_with("absent_") && name.len() == 7 + 16,
                "{name}"
            );
            assert!(
                name[7..]
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            );
            assert_eq!(lab.search(&name).await.unwrap().result, Verdict::Available);
        }
    }

    #[tokio::test]
    async fn random_existing_returns_a_seeded_name() {
        let lab = ready_lab(MemStore::new()).await;
        for _ in 0..50 {
            let name = lab.random_existing().await.unwrap();
            assert_eq!(
                lab.search(&name).await.unwrap().result,
                Verdict::Taken,
                "{name}"
            );
            assert!(name.starts_with("user_"));
        }
    }

    #[tokio::test]
    async fn benchmark_shows_the_bloom_path_skipping_the_database() {
        let lab = ready_lab(MemStore::new().with_delay(Duration::from_millis(5))).await;
        let b = lab.benchmark("definitely_not_here", 3).await.unwrap();
        assert!(b.direct_db_avg_ms >= 5.0, "{b:?}");
        assert!(b.bloom_path_avg_ms < 5.0, "{b:?}");
        assert_eq!(lab.stats().await.unwrap().metrics.total_lookups, 0);
    }
}
