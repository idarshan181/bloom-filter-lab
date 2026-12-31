# 02 — Bloom filter lab: 1M usernames

Read [README.md](README.md) first; it sets the environment, layout, build steps and visualiser rules.

**Detail level: reference repo.** Behaviour below was read from a public demo ("BloomLab", Python + FastAPI). Build it from this brief in Rust; do not copy the reference code.

## What it shows

You type a username. It is hashed into 7 bit positions, the bits light up one by one on a grid, and either one is 0 ("definitely available", the database is never asked) or all are 1 ("maybe taken", so the database confirms). A button finds a real false positive, where the filter says maybe and the database says no.

## Stack

- Rust stable, `axum`, `tokio`, `sqlx` (Postgres), `sha2`, `serde`.
- Postgres 16 in compose (`127.0.0.1:5432`, user/db `bloomlab`, volume `bloomlab_pg_data`).
- Viz: vanilla HTML/JS with a Canvas 2D bit grid, served by axum.

## Data

`usernames(id bigserial primary key, username varchar(128) not null unique, created_at timestamptz not null default now())`. Seed 1,000,000 names `user_000001` … `user_1000000` with Postgres `COPY` (seconds, not minutes). Skip seeding when the count is already ≥ 1,000,000.

## Filter (unit-test every line)

- Sizing: `n = max(row_count, EXPECTED_ELEMENTS = 1_000_000)`, `p = FALSE_POSITIVE_RATE = 0.01`. `m = ceil(-n·ln(p) / ln(2)²)`, `k = round((m/n)·ln 2)`. For n = 1e6: m = 9,585,059 bits, k = 7.
- Hashing: SHA-256 of the UTF-8 username; `h1` = big-endian u64 of digest bytes 0..8, `h2` = bytes 8..16 (use 1 if 0). Position `i` = `(h1 + i·h2) mod m` for i in 0..k (wrapping arithmetic in u128).
- Storage: `Vec<u64>` words; keep a running `bits_set` count updated on each insert (occupancy is O(1), never a scan).
- Built from the DB at start in 50,000-row pages.

## Startup

The HTTP server starts first and serves `/api/init-status` while a background task seeds and builds. Phases and messages: `checking` "Checking username dataset…", `seeding` "Seeding usernames (a / b)…", `building` "Building Bloom filter from N records…", `ready`, `error` with the message. Other API calls return 503 "Bloom filter not ready" until ready.

## Backend contract

| Method | Path | Notes |
|---|---|---|
| GET | `/api/init-status` | `{phase, message, progress_current, progress_total, ready}` |
| GET | `/api/stats` | `{database_count, filter:{n, p, m, k, bits_set, occupancy_percent}, metrics:{total_lookups, db_queries, db_skipped, false_positives, avg_bloom_ms, avg_db_ms}}` |
| GET | `/api/bits?offset=0&limit=16000` | `{offset, limit, total_bits, bits}` (bits as a base64 bitmap) |
| POST | `/api/search` | `{username}` (1–128 chars, else 400) → result below |
| POST | `/api/insert` | `{username}` → 201 `{positions, previous, now}`; 409 "Username already exists" |
| POST | `/api/demo/false-positive` | tries up to 5,000 random `fp_probe_<12 chars>`; returns the first that the filter calls maybe and the DB lacks, with `attempts`; 404 after 5,000 |
| GET | `/api/demo/random-existing` | a random seeded name (pick a random id in range, not `ORDER BY random()`) |
| GET | `/api/demo/random-absent` | an `absent_<16 chars>` name with at least one 0 bit |
| POST | `/api/demo/benchmark` | `{username, iterations 1–500 = 50}` → `{direct_db_avg_ms, bloom_path_avg_ms}` |

Search result: `{username, digest_hex, h1, h2, positions[k], values[k], first_zero_index (null if none), db_queried, db_found, result: "available" | "taken" | "false_positive", bloom_ms, db_ms, sql}`. The DB query runs only when every bit is 1: `SELECT 1 FROM usernames WHERE username = $1 LIMIT 1`.

## Screen

Top bar: "BloomLab", "Probabilistic membership on 1M usernames"; an init banner with a progress bar until ready.

Three columns on desktop; on phone the order is controls, pipeline, bit grid.

- **Controls**: "Username" input (placeholder `e.g. user_000001`), "Search" (primary, Enter works), "Insert"; ghost buttons "Random existing", "Random absent", "Find false positive", "Reset view". Meta card: Database records, Capacity (n), Bits (m), Hash functions (k), Target false-positive rate `1.00%`. Live metrics: Total lookups, DB queries run, DB queries skipped, False positives, Avg bloom ms, Avg DB ms, Occupancy %. "Compare DB vs Bloom path" with its result.
- **Bit array window**: legend 0 unset (grey), 1 set (green), inspecting (amber), zero found (red), just set (green flash). Canvas of 4 px cells; 16,000 bits per window; "Window a–b of m", "Set: n (p%)", "Focus: positions". Buttons "← Earlier bits", "Center on selection", "Later bits →". Positions outside the window show as edge markers. Note: "A sliding window over the real 9.6M-bit filter."
- **Execution pipeline**: six step cards — 1 Input, 2 Hashing (digest, h1, h2), 3 Bit positions, 4 Bit check, 5 Database (skipped, with "A bit was 0 — definitely not in the set", or the SQL and found), 6 Result. Final badge: "USERNAME TAKEN" (red), "USERNAME AVAILABLE" (green), "FALSE POSITIVE — filter said maybe, database said no" (blue).

Messages and errors appear as inline toasts, never browser alerts.

## Click flow

1. Load → banner progresses through the phases → stats and the first window draw.
2. "Search" → controls dim; steps reveal 120–160 ms apart; at step 4 the grid centres on the positions and each bit turns amber for 280 ms; the first 0 turns red and the check stops; step 5 says skipped or shows the query; badge appears; metrics update. A newer search cancels the running animation.
3. "Random existing" / "Random absent" → fill the input only.
4. "Find false positive" → fills the input and runs the search animation to the blue badge, with "found after N attempts".
5. "Insert" → bits that flip 0 → 1 flash green for 300 ms; toast "Inserted <name>". Duplicate → toast "Username already exists".
6. "Compare DB vs Bloom path" → two bars, direct DB vs bloom path average ms, with the note that timings vary.
7. "Reset view" → clears highlights, pipeline and badge; window back to 0.

## Walkthrough: check you understand it

Banner loading 1M names → search `user_000001` (7 amber bits, DB queried, TAKEN) → Random absent → search (red bit, DB skipped, AVAILABLE) → Find false positive (blue badge) → insert a new name (green flips) → benchmark.

## Run (PowerShell)

```powershell
Copy-Item .env.example .env
docker compose up -d
cargo run --release
Start-Process http://localhost:8000
```

## Acceptance checks

- Unit tests: m and k for n = 1e6, p = 0.01; positions for a fixed username match a precomputed vector; inserting then querying is always "maybe"; `bits_set` equals a full popcount after 10,000 random inserts.
- Measured false-positive rate on 100,000 absent names is between 0.7% and 1.3%.
- `/api/init-status` answers within 100 ms during seeding.
- `/api/stats` answers in under 5 ms with the full filter loaded.
- Over-length username → 400 with a message; no DB error leaks.
