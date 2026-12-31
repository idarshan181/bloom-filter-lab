# Plan: Bloom filter lab

Brief: `docs/BRIEF.md` (copied from `documentation/briefs/02-bloom-filter.md` by `new-project.sh`).

Language: **Rust**, as the brief says.

**Reference code:** the brief describes `github.com/DarshanGupta17/bloom-filters-demo` (Python + FastAPI), which inspired this lab. In practice:
- `frontend/` (HTML, CSS, JS) is the starting point for `viz/`. Adapt it to this repo's API field names, and replace every `alert()` with inline toasts.
- The Python backend is a behaviour reference only. The Rust code follows the brief, which is stricter: O(1) `bits_set`, `COPY` seeding, keyset paging, random id instead of `ORDER BY RANDOM()`, base64 bitmap.
- Its `docker-compose.yml` is a setup reference. It binds host port 5432, which this repo never does.

## Core rule in my own words

(Darshan writes this after reading the brief: what k bits a name maps to, why one 0 bit proves "absent", why all 1s only means "maybe", and why you cannot delete.)

## Environment (overrides the brief)

| Thing | Brief says | This repo |
|---|---|---|
| Stack | Rust stable, axum, tokio, sqlx, sha2, serde | same: axum 0.8, tokio, sqlx 0.9 (`postgres`, `runtime-tokio`), sha2, serde, plus base64, rand 0.10, tower-http (`ServeDir`), async-trait, tracing |
| Shell and tasks | PowerShell | WSL, `make up / test / test-int / dev / down` |
| API and viz | `localhost:8000` | `localhost:8002`; axum serves `viz/` on the same port |
| Postgres | 16 on host port 5432, user/db `bloomlab` | 18 on host port 5502 (`postgres:18-alpine`), `app` / `app` from `.env` |
| Volume | `bloomlab_pg_data` | `pgdata` (template default) |
| Run | `cargo run --release` + `docker compose up` | one `make up` |

**One command runs everything.** `make up` (`docker compose up -d --build --wait`) starts `postgres` and `app`. The `app` service:
- builds from `server/Dockerfile`. It is a multi-stage build: `rust:1-slim` builds in release with a dependency-only layer cached first, then `debian:stable-slim` runs it. The build context is the repo root, so `viz/` is copied to `/srv/viz`.
- listens on `0.0.0.0:8002`. It gets `DATABASE_URL` (`postgres:5432`), `EXPECTED_ELEMENTS`, `FALSE_POSITIVE_RATE` and `VIZ_DIR=/srv/viz` from compose.
- bind-mounts `./viz` over `/srv/viz`, so page edits show without a rebuild. Rust edits need `make up` again, or use `make dev`.
- waits for the Postgres health check and has its own health check on `GET /api/init-status`. `--wait` therefore returns while seeding is still running, which is correct: the banner shows progress.
- publishes `127.0.0.1:8002:8002`.

`make dev` runs `cd server && cargo run --release` on the host against the compose Postgres on 5502. Release mode matters: a debug build hashes 1M names slowly and misses the 5 ms stats target. `make test` runs `cargo test --release`. `make test-int` runs `cargo test --release -- --ignored`: the integration tests start their own Postgres 18 with testcontainers.

## Design

Two layers. `BloomFilter` is a pure data structure with no I/O. `BloomLab` is the deep module that holds every rule in the brief: init phases, the search decision, metrics, demos. Routes only translate HTTP to calls on `BloomLab`.

### `BloomFilter` (`filter.rs`)

```rust
pub struct BloomFilter { n: u64, p: f64, m: u64, k: u32, words: Vec<u64>, bits_set: u64 }

impl BloomFilter {
    pub fn new(n: u64, p: f64) -> Self                     // m = ceil(-n ln p / ln2^2), k = round(m/n ln 2), both >= 1
    pub fn hashes(name: &str) -> Hashes                    // { digest: [u8; 32], h1: u64, h2: u64 } with h2 = 1 if 0
    pub fn positions_from(&self, h1: u64, h2: u64) -> Vec<u64>   // (h1 + i*h2) mod m in u128
    pub fn positions(&self, name: &str) -> Vec<u64>
    pub fn get(&self, pos: u64) -> bool
    pub fn insert(&mut self, name: &str) -> Insert         // { positions, previous: Vec<u8>, now: Vec<u8> }; bits_set += newly flipped
    pub fn check(&self, name: &str) -> Check               // { hashes, positions, values, first_zero_index: Option<usize> }
    pub fn window(&self, offset: u64, limit: u64) -> (u64, u64, Vec<u8>)  // clamped offset, real limit, packed bytes
    pub fn n(&self), p(), m(), k(), bits_set(), occupancy_percent()
}
```

- `check` reads all k values, so the page can show every bit. `first_zero_index` is the index of the first 0, or `None`. The animation stops at the first 0; the data is complete.
- `window` packs bit `offset + j` into byte `j / 8`, bit `j % 8`, least significant bit first. The route base64-encodes it, and the page decodes it the same way.
- `bits_set` is updated only in `insert`. A test checks it against `words.iter().map(count_ones).sum()`.

### `BloomLab` (`lab.rs`)

```rust
pub struct BloomLab { store: Arc<dyn UsernameStore>, cfg: Config, state: RwLock<State>, metrics: Mutex<Metrics>, rng: Mutex<StdRng> }

impl BloomLab {
    pub fn new(store: Arc<dyn UsernameStore>, cfg: Config, rng: StdRng) -> Self
    pub async fn init(&self)                                // checking -> seeding -> building -> ready | error
    pub fn init_status(&self) -> InitStatus                 // never waits on the store
    pub async fn stats(&self) -> Result<Stats, LabError>
    pub fn bits(&self, offset: u64, limit: u64) -> Result<BitWindow, LabError>
    pub async fn search(&self, name: &str) -> Result<SearchResult, LabError>
    pub async fn insert(&self, name: &str) -> Result<Insert, LabError>
    pub async fn find_false_positive(&self) -> Result<FalsePositive, LabError>
    pub async fn random_existing(&self) -> Result<String, LabError>
    pub fn random_absent(&self) -> Result<String, LabError>
    pub async fn benchmark(&self, name: &str, iterations: u32) -> Result<Benchmark, LabError>
}
// LabError: NotReady (503), Duplicate (409), NotFound (404), Store(anyhow) (500, logged, generic message)
```

What callers must know beyond the types:
- Every call except `init_status` returns `NotReady` until the phase is `ready`.
- `search` queries the store only when every bit is 1. Then `taken` if found, else `false_positive`. With a 0 bit: `available`, `db_queried: false`. `sql` is the literal `SELECT 1 FROM usernames WHERE username = $1 LIMIT 1`, or `null` when skipped.
- `insert` writes Postgres first. Only on success does it set the bits. A duplicate returns `Duplicate` and leaves the filter unchanged.
- Metrics count only `search`. `find_false_positive` and `benchmark` probe the filter directly, so they do not inflate the counters. The page then runs a real `/api/search` for the name it found.
- Username validation (1–128 characters, counted as chars, not bytes; no NUL, which Postgres text cannot store) happens in the routes, the trust boundary. `BloomLab` assumes valid input.

Hidden inside `BloomLab`: sizing from the row count (`n = max(count, EXPECTED_ELEMENTS)`), the 50,000-row keyset build, progress numbers, metrics and running averages, probe-name generation (`fp_probe_` + 12, `absent_` + 16, lowercase a–z0–9), the 5,000-attempt limit, and timing with `Instant`.

Locking: `state` is a `std::sync::RwLock`. `search` takes a read lock to check bits, releases it, then awaits the store. `insert` awaits the store first, then takes the write lock to set bits. No lock is held across an `.await`.

### Seam

| Seam | Real adapter | Fake adapter (tests) | What varies |
|---|---|---|---|
| `UsernameStore` (`#[async_trait]`): `prepare` (schema; called first in `init`), `count`, `seed(target, progress)`, `page(after_id, limit) -> Vec<(i64, String)>`, `exists`, `insert -> Inserted \| Duplicate`, `id_range`, `name_at_or_after(id)` | `PgStore` (sqlx `PgPool`) | `MemStore` (`Mutex<Vec<String>>` + `HashSet`; optional delay; optional failure) | where names live |
| RNG | `rand::make_rng::<StdRng>()` (OS entropy) | `StdRng::seed_from_u64(7)` | probe names, random id |

`Arc<dyn UsernameStore>` keeps the axum handlers non-generic.

`PgStore` details:
- Schema in `prepare()` (`connect` only builds a lazy pool, so the server binds while Postgres is down): `usernames(id bigserial primary key, username varchar(128) not null unique, created_at timestamptz not null default now())`. Idempotent; no extra index (the unique constraint is the index).
- `seed`: if `count >= target`, do nothing. Otherwise, in one transaction: `CREATE TEMP TABLE seed(username text) ON COMMIT DROP`, then `COPY seed FROM STDIN` in 100,000-row chunks via `copy_in_raw`, with progress after each chunk. Then `INSERT INTO usernames(username) SELECT username FROM seed ORDER BY username ON CONFLICT DO NOTHING`. A crash mid-seed commits nothing, and names a user inserted earlier do not break the seed.
- `page`: `SELECT id, username FROM usernames WHERE id > $1 ORDER BY id LIMIT $2`.
- `random_existing`: random id in `id_range()`, then `SELECT username FROM usernames WHERE id >= $1 ORDER BY id LIMIT 1`.
- Unique violation (`23505`) maps to `Duplicate`. Every other DB error is `Store`, logged, and returned as 500 `{"detail":"Internal error"}`.

### HTTP

Contract exactly as the brief's table, with these choices:
- Error body is `{"detail": "..."}`, which the page reads.
- A bad JSON body, a missing field, or a username that is outside 1–128 or contains a NUL character returns 400 with a message, never 422. Use a custom `Json` extractor that maps the rejection.
- `/api/bits`: `limit` defaults to 16,000 and is capped at 64,000; `offset` is clamped to `[0, m)`.
- `/api/demo/benchmark`: `iterations` outside 1–500 returns 400; default 50.
- `/api/insert` success is 201.
- The page itself does not wait for init: `/` and static files are served at once.

### Layout

```
server/
  Cargo.toml
  Dockerfile
  src/
    main.rs        config from env, PgPool, BloomLab, spawn init, router, serve on 0.0.0.0:8002
    lib.rs         pub mod filter, lab, store, api
    filter.rs      BloomFilter + unit tests
    lab.rs         BloomLab, results, Metrics, InitStatus, LabError
    store.rs       UsernameStore trait, PgStore, MemStore
    api.rs         router(lab, viz_dir), handlers, Json extractor, error mapping
  tests/
    api.rs         oneshot requests against router(MemStore)
    integration.rs #[ignore] testcontainers Postgres 18
viz/               index.html, app.js, style.css (rewritten from scratch in December 2026, inspired by the reference repo)
```

## Test cases (numbers from the brief)

Unit, `filter.rs`:
1. `BloomFilter::new(1_000_000, 0.01)` gives m = 9,585,059 and k = 7.
2. `user_000001`: digest `c284b4f08f57ee7cf516800050163bf1ee1ddac116c61b84ae09cd5d372147c9`, h1 = 14016526885573881468, h2 = 17660443727611968497, positions `[6893257, 3761804, 630351, 7083957, 3952504, 821051, 7274657]`.
3. `hello`: positions `[5348415, 8493974, 2054474, 5200033, 8345592, 1906092, 5051651]`.
4. `positions_from(u64::MAX, u64::MAX)` on the 1e6 filter gives `[8404851, 7224643, 6044435, 4864227, 3684019, 2503811, 1323603]`, with no overflow panic.
5. `hashes` maps h2 = 0 to 1. Test it through a helper that takes the raw digest bytes.
6. 10,000 random inserts, then each one checks as "maybe" (no `first_zero_index`).
7. After those inserts, `bits_set` equals the full popcount.
8. `window` packing: set bits 0, 9 and 15,999. Window(0, 16,000) has those bits set in LSB-first bytes, and `limit` is clamped at the end of m.
9. False-positive rate: insert `user_000001..=user_1000000`, check 100,000 `absent_…` names; the rate is between 0.7% and 1.3%.

Core, `lab.rs` on `MemStore`:
10. Init phases run `checking`, `seeding`, `building`, `ready` with correct progress totals. A failing store ends in `error` with its message.
11. Before ready, every call returns `NotReady`.
12. Search for an absent name: `available`, `db_queried: false`, `first_zero_index` set, `db_skipped` +1.
13. Search for a seeded name: `taken`, the SQL string, `db_queries` +1.
14. A tiny filter (n = 100, p = 0.5) with 100 seeds: `find_false_positive` returns a name the store lacks and the filter calls maybe, with `attempts >= 1`. An empty filter gives `NotFound` after 5,000.
15. Insert reports `previous` and `now`, and `bits_set` rises by the number of flips. A duplicate returns `Duplicate` and leaves `bits_set` unchanged.
16. `random_absent` always has at least one 0 bit. `random_existing` returns a seeded name.
17. `avg_bloom_ms` and `avg_db_ms` are running means over searches; DB time counts only searches that queried.

API, `tests/api.rs`: 503 before ready; 400 for an empty name, a 129-char name, bad JSON and iterations 0 or 501; 201 then 409 on insert; `/api/bits` defaults; search result field names match the brief.

Integration, `tests/integration.rs` (Postgres 18 via testcontainers):
- Seed 1M names in under 30 s; a second run is skipped and the count stays 1,000,000.
- `insert` of an existing name returns `Duplicate`.
- `random_existing` returns a `user_` name.
- `/api/init-status` answers in under 100 ms while seeding runs.
- `/api/stats` answers in under 5 ms with the full filter loaded.
- A 129-char name returns 400 without any DB error text.

## Failure modes to inject

| Failure | My prediction | What actually happened |
|---|---|---|
| Search `user_000001` (present) | | |
| Search a random absent name | | |
| Find false positive: how many attempts at ~1% FP? | | |
| Insert 2M extra names into a filter sized for 1M: FP rate? | | |
| "Delete" a name by clearing its 7 bits, then search names that shared a bit | | |
| Benchmark: direct DB vs bloom path for an absent name | | |

## Tickets

Tracked in [TICKETS.md](TICKETS.md).

## Who writes what this time

- Tests and core: implementer model, then Claude (Opus) explains every non-obvious line in caveman style.
- Core rule and predictions: Darshan, before reading the code.

## Done when

`make test` and `make test-int` are green. A single `make up` serves the page on `localhost:8002`, the banner runs to ready, and the brief's walkthrough runs start to finish without a manual fix.
