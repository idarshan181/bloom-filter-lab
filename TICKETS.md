# Tickets: Bloom filter lab

Vertical slices from [PLAN.md](PLAN.md), built in order. A ticket starts only when every ticket in "Blocked by" is done.

How to work a ticket:
1. Set its status to `in progress`.
2. Write the failing tests first, then the code, until the ticket's tests and all earlier tests pass (`make test`).
3. Commit with the ticket id in the message, e.g. `T1: BloomFilter sizing, hashing and storage`.
4. Set its status to `done`, fill in the commit hash, and add one line to "Notes" for anything the next ticket must know.

| # | Ticket | Blocked by | Status | Commit |
|---|---|---|---|---|
| T0 | Scaffold | none | done | c4550a3 |
| T1 | Filter core | T0 | done | 8adb827 |
| T2 | Store and startup | T1 | done | 9c57160 |
| T3 | Search, insert, stats, bits | T2 | done | 199fcfc |
| T4 | Demos | T3 | done | 52421a3 |
| T5 | Integration tests | T4 | done | 290cb97 |
| T6 | Visualiser | T4 | done | 95b1000 |

## What each ticket delivers

**T0 Scaffold.** From `~/Developer/system-design`, run `bin/new-project.sh 02 bloom-filter-lab rust "Bloom filter lab"`. It keeps this PLAN.md and TICKETS.md, and it creates the private GitHub repo. Then add `server/Cargo.toml`, `server/Dockerfile` and the `app` service in `compose.yaml` as PLAN.md describes. Change the Makefile: `up` adds `--build`, `dev` uses `cargo run --release`, `test` uses `cargo test --release`, and add `test-int` and `logs`. Add `EXPECTED_ELEMENTS` and `FALSE_POSITIVE_RATE` to `.env.example`. Done when `make up` starts both services healthy and a stub `GET /api/init-status` answers on `localhost:8002`.

**T1 Filter core.** `filter.rs` with every method in PLAN.md's `BloomFilter` interface. Tests 1–9. Test 9 builds a 1M filter, so it relies on `--release`.

**T2 Store and startup.** `UsernameStore`, `PgStore` (schema, `COPY` seed through a temp table, keyset `page`), `MemStore`. `BloomLab::new`, `init`, `init_status`, `LabError` and the not-ready gate. `main.rs` spawns `init` after the server binds. Routes: `GET /api/init-status`; the static `viz/` stub at `/`. Tests 10–11.

**T3 Search, insert, stats, bits.** `search`, `insert`, `stats`, `bits` and metrics. Routes `POST /api/search`, `POST /api/insert`, `GET /api/stats` and `GET /api/bits`, with the 400 `Json` extractor and the error mapping. Tests 12, 13, 15, 17, plus the matching `tests/api.rs` cases.

**T4 Demos.** `find_false_positive`, `random_existing`, `random_absent`, `benchmark`, and their four routes. Test 14, test 16, and the API cases for benchmark iterations.

**T5 Integration tests.** `tests/integration.rs` passes against real Postgres 18 started by testcontainers (`make test-int`), with every check in PLAN.md's integration list.

**T6 Visualiser.** `viz/` (`index.html`, `style.css`, `app.js`). The page was rewritten from scratch in December 2026 and was inspired by `DarshanGupta17/bloom-filters-demo`. It meets the brief:
- Use this API's fields (`positions`, `values`, `result`, `first_zero_index`; `/api/bits` with a base64 bitmap; `random-absent`).
- Inline toasts, never `alert()`.
- Build the screen spec: 4 px canvas cells, 16,000-bit window, edge markers, three-column layout, and phone order controls, pipeline, grid.
- Add the click-flow timings: steps 120–160 ms apart, amber 280 ms, green flash 300 ms, and a newer search cancels the running animation.

Done when the brief's walkthrough runs in the browser on `localhost:8002` without a manual fix.

## Notes

- T0: versions are axum 0.8, sqlx 0.9, rand 0.10 (OS-seeded RNG is `rand::make_rng::<StdRng>()`, no `from_entropy`). `lib.rs` exposes `router(viz_dir)`; `tests/api.rs` pins the stub `/api/init-status` JSON, so T2 updates that test when the real state lands. The compose health check needs `GET /api/init-status` to return 200. The Dockerfile copies `viz/`, so keep `viz/.gitkeep` until T6 adds real files.
- T1: `BloomFilter::insert` returns `previous`/`now` as 0/1 bytes; `Hashes::from_digest` is the test hook for h2 = 0; the 1M test (about 0.2 s in release) lives in `filter.rs`.
- T2: `BloomLab::bits` already exists (the not-ready test uses it); `MemStore` has `with_delay`, `failing` (`with_names` was deleted in the review fixes). `router(lab, viz_dir)` is the new signature. The init `error` message is the raw store error text (the brief asks for it).
- T3: `stats` answers from memory (`database_count` is cached at init and bumped on insert, because COUNT(*) on 1M rows would miss the 5 ms target). `h1`/`h2` are JSON numbers above 2^53, so the viz must display them without float rounding (use `BigInt` or read the text).
- T4: demo probes use `filter.check` directly and never touch metrics; `BloomLab::init` sizes the filter with `max(rows, expected, 1)` so an empty config cannot divide by zero.
- T5: integration tests use `testcontainers-modules` 0.15 (needs testcontainers 0.27, re-exported, so no direct dep); `make test-int` takes about 30 s.
- T6: built in a parallel worktree against the contract, merged at be8cd43; verified end to end in Chromium against the real stack (walkthrough: taken, available with DB skipped, false positive, insert, duplicate toast, benchmark; 390 px has no overflow). Review fixes after merge: server binds before connecting to Postgres, config validated at startup, JSON 400 for bad /api/bits queries, 500 mapping tested, Center on selection starts at the second position.
