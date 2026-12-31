//! The seam between BloomLab and wherever usernames live: Postgres in production, memory in tests.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Result, anyhow};
use async_trait::async_trait;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};

#[derive(Debug, PartialEq, Eq)]
pub enum Inserted {
    Inserted,
    Duplicate,
}

pub type Progress<'a> = &'a (dyn Fn(u64) + Send + Sync);

const SEED_CHUNK: u64 = 100_000;

/// Seeded names are `user_000001` ... `user_1000000` (zero-padded to at least 6 digits).
fn seed_name(i: u64) -> String {
    format!("user_{i:06}")
}

#[async_trait]
pub trait UsernameStore: Send + Sync {
    /// One-time setup (schema) that needs the backend to be reachable. Runs inside `BloomLab::init`.
    async fn prepare(&self) -> Result<()>;
    async fn count(&self) -> Result<u64>;
    /// Make sure at least `target` rows exist; does nothing when `count >= target`. `progress` gets rows done so far.
    async fn seed(&self, target: u64, progress: Progress<'_>) -> Result<()>;
    /// Keyset page: rows with `id > after_id`, ordered by id.
    async fn page(&self, after_id: i64, limit: i64) -> Result<Vec<(i64, String)>>;
    async fn exists(&self, name: &str) -> Result<bool>;
    async fn insert(&self, name: &str) -> Result<Inserted>;
    async fn id_range(&self) -> Result<Option<(i64, i64)>>;
    async fn name_at_or_after(&self, id: i64) -> Result<Option<String>>;
}

pub struct PgStore {
    pool: PgPool,
}

impl PgStore {
    /// Builds the pool without touching the database, so the server can bind while Postgres is down.
    pub fn connect(url: &str) -> Result<Self> {
        // Short acquire timeout so a down database reaches the `error` phase in seconds, not 30 s.
        let pool = PgPoolOptions::new()
            .acquire_timeout(Duration::from_secs(5))
            .connect_lazy(url)?;
        Ok(PgStore { pool })
    }
}

#[async_trait]
impl UsernameStore for PgStore {
    async fn prepare(&self) -> Result<()> {
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS usernames (
                id bigserial PRIMARY KEY,
                username varchar(128) NOT NULL UNIQUE,
                created_at timestamptz NOT NULL DEFAULT now())",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn count(&self) -> Result<u64> {
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM usernames")
            .fetch_one(&self.pool)
            .await?;
        Ok(n as u64)
    }

    async fn seed(&self, target: u64, progress: Progress<'_>) -> Result<()> {
        if self.count().await? >= target {
            return Ok(());
        }
        // One transaction: a crash mid-seed commits nothing.
        let mut tx = self.pool.begin().await?;
        sqlx::query("CREATE TEMP TABLE seed(username text) ON COMMIT DROP")
            .execute(&mut *tx)
            .await?;
        let mut done = 0;
        while done < target {
            let end = (done + SEED_CHUNK).min(target);
            let mut buf = String::with_capacity(((end - done) * 12) as usize);
            for i in done + 1..=end {
                buf.push_str(&seed_name(i));
                buf.push('\n');
            }
            let mut copy = tx.copy_in_raw("COPY seed FROM STDIN").await?;
            copy.send(buf.as_bytes()).await?;
            copy.finish().await?;
            done = end;
            progress(done);
        }
        // ON CONFLICT: names a user inserted earlier must not break the seed.
        sqlx::query("INSERT INTO usernames(username) SELECT username FROM seed ORDER BY username ON CONFLICT DO NOTHING")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn page(&self, after_id: i64, limit: i64) -> Result<Vec<(i64, String)>> {
        let rows =
            sqlx::query("SELECT id, username FROM usernames WHERE id > $1 ORDER BY id LIMIT $2")
                .bind(after_id)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }

    async fn exists(&self, name: &str) -> Result<bool> {
        let row = sqlx::query("SELECT 1 FROM usernames WHERE username = $1 LIMIT 1")
            .bind(name)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    async fn insert(&self, name: &str) -> Result<Inserted> {
        match sqlx::query("INSERT INTO usernames(username) VALUES ($1)")
            .bind(name)
            .execute(&self.pool)
            .await
        {
            Ok(_) => Ok(Inserted::Inserted),
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => Ok(Inserted::Duplicate),
            Err(e) => Err(e.into()),
        }
    }

    async fn id_range(&self) -> Result<Option<(i64, i64)>> {
        let row = sqlx::query("SELECT min(id), max(id) FROM usernames")
            .fetch_one(&self.pool)
            .await?;
        let (lo, hi): (Option<i64>, Option<i64>) = (row.get(0), row.get(1));
        Ok(lo.zip(hi))
    }

    async fn name_at_or_after(&self, id: i64) -> Result<Option<String>> {
        Ok(
            sqlx::query_scalar("SELECT username FROM usernames WHERE id >= $1 ORDER BY id LIMIT 1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?,
        )
    }
}

/// In-memory fake. Ids are 1-based positions in insertion order.
#[derive(Default)]
pub struct MemStore {
    rows: Mutex<(Vec<String>, HashSet<String>)>,
    delay: Duration,
    /// When set, every call except `prepare` fails with this message.
    fail_with: Mutex<Option<String>>,
    fail_prepare: Option<String>,
}

impl MemStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sleep this long in every call, so tests can watch the init phases go by.
    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    /// Every call fails with this message.
    pub fn failing(message: &str) -> Self {
        let store = Self::default();
        store.break_now(message);
        store
    }

    /// Only `prepare` fails; everything else works.
    pub fn failing_prepare(message: &str) -> Self {
        MemStore {
            fail_prepare: Some(message.into()),
            ..Self::default()
        }
    }

    /// From now on every call fails, e.g. after init is ready.
    pub fn break_now(&self, message: &str) {
        *self.fail_with.lock().unwrap() = Some(message.into());
    }

    fn push(&self, name: String) -> bool {
        let mut g = self.rows.lock().unwrap();
        if g.1.insert(name.clone()) {
            g.0.push(name);
            true
        } else {
            false
        }
    }

    async fn gate(&self) -> Result<()> {
        if !self.delay.is_zero() {
            tokio::time::sleep(self.delay).await;
        }
        match &*self.fail_with.lock().unwrap() {
            Some(m) => Err(anyhow!("{m}")),
            None => Ok(()),
        }
    }
}

#[async_trait]
impl UsernameStore for MemStore {
    async fn prepare(&self) -> Result<()> {
        match &self.fail_prepare {
            Some(m) => Err(anyhow!("{m}")),
            None => Ok(()),
        }
    }

    async fn count(&self) -> Result<u64> {
        self.gate().await?;
        Ok(self.rows.lock().unwrap().0.len() as u64)
    }

    async fn seed(&self, target: u64, progress: Progress<'_>) -> Result<()> {
        self.gate().await?;
        if self.rows.lock().unwrap().0.len() as u64 >= target {
            return Ok(());
        }
        for i in 1..=target {
            self.push(seed_name(i));
        }
        progress(target);
        Ok(())
    }

    async fn page(&self, after_id: i64, limit: i64) -> Result<Vec<(i64, String)>> {
        self.gate().await?;
        let g = self.rows.lock().unwrap();
        Ok(g.0
            .iter()
            .enumerate()
            .skip(after_id as usize)
            .take(limit as usize)
            .map(|(i, n)| (i as i64 + 1, n.clone()))
            .collect())
    }

    async fn exists(&self, name: &str) -> Result<bool> {
        self.gate().await?;
        Ok(self.rows.lock().unwrap().1.contains(name))
    }

    async fn insert(&self, name: &str) -> Result<Inserted> {
        self.gate().await?;
        Ok(if self.push(name.to_string()) {
            Inserted::Inserted
        } else {
            Inserted::Duplicate
        })
    }

    async fn id_range(&self) -> Result<Option<(i64, i64)>> {
        self.gate().await?;
        let len = self.rows.lock().unwrap().0.len() as i64;
        Ok((len > 0).then_some((1, len)))
    }

    async fn name_at_or_after(&self, id: i64) -> Result<Option<String>> {
        self.gate().await?;
        Ok(self
            .rows
            .lock()
            .unwrap()
            .0
            .get((id.max(1) - 1) as usize)
            .cloned())
    }
}
