# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

One user: Darshan, learning system design. He runs BloomLab locally to see and understand how a Bloom filter works. Nobody else is expected to use it, and it is not demoed or published.

## Product Purpose

BloomLab is a visual lab for a Bloom filter in front of a Postgres table of 1,000,000 usernames. You type a username and watch it become a SHA-256 digest, then two 64-bit numbers (h1, h2), then k bit positions, then a bit-by-bit check. Either one bit is 0 ("definitely available", and the database is never asked) or every bit is 1 ("maybe taken", so the database confirms).

Success has two equal parts:

1. **Understanding.** After one search, the user can explain why any 0 means the name was never added, why all 1s only means "maybe", and when the database is asked.
2. **Proof at scale.** The page shows the mechanism working on real data: 1M seeded rows, real false positives found on demand, and measured bloom-path and DB-path timings.

## Positioning

Every number on screen is real. The digest, h1, h2, positions and bit values come from the running Rust server and the real 9.6M-bit filter, and the page rechecks the position arithmetic with BigInt. Nothing is a canned animation.

## Operating Context

- Runs locally only: `make up` starts Postgres and the app, and the page is served at `http://localhost:8002/`. No hosted or paid services.
- Used on a desktop browser while studying, often next to the code (`server/src/filter.rs`, `server/src/lab.rs`) and PLAN.md.
- It is part of a series of system-design labs, but it shares nothing with sibling projects.

## Capabilities and Constraints

- Actions, as labelled on the page: Check, Add, Stored name, Unused name, Hunt false positive (up to 5,000 probes), Clear view, Time both paths, and windowing over the bit array (16,000 bits per window).
- Filter: n = max(rows, 1,000,000), p = 0.01, giving m ≈ 9,585,059 bits and k = 7. Bits are never cleared, so the filter cannot delete. m grows slightly after inserts, because n follows the row count.
- Stack: the Rust (axum) server serves a vanilla HTML/CSS/JS visualiser from `viz/`, with a Canvas 2D bit grid. There is no framework or build step, and fonts are self-hosted.
- The API contract in docs/BRIEF.md and PLAN.md is fixed. Bad input returns 400 `{"detail"}`, a duplicate returns 409, and 503 means the filter is not ready.
- The screen content in docs/BRIEF.md is binding, but its look is free:
  - **Keep:** the six pipeline steps (Input, Hashing, Bit positions, Bit check, Database, Result); the metric labels; the colour meaning of bit states (0 unset, 1 set, inspecting, zero found, just set); and the badge wording ("USERNAME TAKEN", "USERNAME AVAILABLE", "FALSE POSITIVE: filter said maybe, database said no").
  - **Free to change:** fonts, layout details, spacing and styling.
- Messages appear as inline toasts, never browser alerts.

## Evidence on Hand

- A real dataset: 1,000,000 seeded usernames (`user_000001` … `user_1000000`) in Postgres, plus anything inserted.
- Live metrics from the server: lookups, DB queries run and skipped, false positives, average bloom ms and DB ms, occupancy.
- The benchmark endpoint returns measured averages. Timings vary between runs and must be shown as measured, never as fixed claims.
- There are no testimonials, users, or published results. Do not invent any.

## Product Principles

1. **Show the real mechanism.** Every value shown comes from the live filter, never from an illustration.
2. **Teach in the order the algorithm runs.** Hash, then positions, then bits, then the database gate, then the result. Each step says what it does before and after it runs.
3. **Colour means a bit state.** The bit-state colours are kept for bits and verdicts, so colour always carries meaning.
4. **Prove it, don't claim it.** Scale, false positives and speed are shown by running them on demand, not stated.
5. **Local and self-contained.** No external services, fonts or tracking. Everything works offline once `make up` has run.
