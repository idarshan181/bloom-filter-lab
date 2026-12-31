# How a Bloom filter works

The concept first, then how this lab builds it, then how to use it in a system design answer.

Read one part at a time. Each part ends with a **Checkpoint**: one question to answer before you move on.

---

## 0. TL;DR

- A Bloom filter is a **bit array** plus **k hash functions**. It answers "have I seen this before?".
- **Insert** a name: hash it to k positions and set those bits to 1.
- **Check** a name: read the same k positions.
  - Any bit is **0**, so the name was **definitely never added**.
  - All bits are **1**, so the name was **maybe** added. Ask the real database to be sure.
- It is tiny: 1M names at a 1% false-positive rate need about **1.2 MB**.
- It costs two things. Sometimes it says "maybe" for a name that is not there (a **false positive**). And you **cannot delete**.

---

## 1. The problem

A sign-up form asks: "is `darshan_17` taken?"

- The truth lives in Postgres: 1M usernames.
- Every keystroke or form check means one database round trip.
- Most names people type are **free**, so most lookups find nothing. The database does work just to say "no".

What we want is a cheap, in-memory check that can say **"no" with certainty**, so the database only sees the names that might be taken.

> **In one line:** skip the expensive lookup when the answer is "no".

**Checkpoint:** why is "most answers are no" important for this to pay off?

---

## 2. One picture

The filter is `m` bits, all starting at 0. Here m = 16 and k = 3, to keep it small. The positions are real: the same SHA-256 double hashing as the lab (part 5), with m = 16.

```
index:  0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15
start:  0 0 0 0 0 0 0 0 0 0 0  0  0  0  0  0

insert "ana"  -> hashes to 10, 8, 6  -> set them
        0 0 0 0 0 0 1 0 1 0 1  0  0  0  0  0

insert "bob"  -> hashes to 10, 1, 8  -> set them (10 and 8 are already 1)
        0 1 0 0 0 0 1 0 1 0 1  0  0  0  0  0

check  "cy"   -> hashes to 10, 1, 8  -> all three are 1 -> maybe (it was never added: false positive)
check  "dee"  -> hashes to 15, 3, 7  -> bit 15 is 0     -> definitely not added
```

"cy" never went in. It lands on exactly the bits "bob" set. That is a false positive.

16 bits is a toy, so collisions come fast. The sizing math in part 4 says 16 bits and 3 hashes suit about 4 names, at about a 15% false-positive rate.

To check the positions yourself:

```bash
python3 -c "
import hashlib
for n in ['ana', 'bob', 'cy', 'dee']:
    d = hashlib.sha256(n.encode()).digest()
    h1 = int.from_bytes(d[:8], 'big'); h2 = int.from_bytes(d[8:16], 'big') or 1
    print(n, [(h1 + i * h2) % 16 for i in range(3)])
"
```

> **In one line:** names share bits, so a full set of 1s can come from other names.

**Checkpoint:** which name set bit 6, and which set bit 1?

---

## 3. Two answers, not three

| Bits found | Answer | Can it be wrong? |
|---|---|---|
| at least one **0** | **definitely not** in the set | **Never.** Insert always sets all k bits, and bits never go back to 0. |
| all **1** | **maybe** in the set | **Yes.** Other names may have set every one of those bits. |

- **No false negatives.** If a name was added, its check is always "maybe".
- **False positives are allowed.** That is the price of being small.
- So the filter is a **gate**, not the truth. A "maybe" still goes to the database.

> **In one line:** a 0 is proof; all 1s is only a hint.

**Checkpoint:** what single rule of insert makes "definitely not" safe?

---

## 4. Sizing: m, k and the false-positive rate

You choose two inputs:

- `n`: how many items you expect to insert.
- `p`: the false-positive rate you accept, for example 1% = 0.01.

The filter derives the rest (this is `BloomFilter::new` in `server/src/filter.rs`):

```
m = ceil( -n · ln p / (ln 2)² )      bits in the array
k = round( (m / n) · ln 2 )          hash functions
```

Worked for this lab, n = 1,000,000 and p = 0.01:

| Quantity | Value | Meaning |
|---|---|---|
| m | 9,585,059 bits | about 1.2 MB (9,585,059 / 8 = 1,198,133 bytes) |
| m / n | about 9.6 bits per name | the rule of thumb at 1% |
| k | 7 | 7 bits per name |
| bits set after 1M names | about 52% | `1 − e^(−k·n/m)`; the page shows 51.83% live |

For comparison, the 1M names alone are about 11 MB of text, before any table or index overhead.

**The false-positive rate once n items are in:**

```
p ≈ ( 1 − e^(−k·n/m) )^k
```

Two useful facts:

- With the best k, about **half the bits are 1**. More than half means the filter is getting full.
- Each 10× lower p costs about **4.8 more bits per item**: 1% is about 9.6, 0.1% about 14.4, and 0.01% about 19.2.

**Overfilling.** `m` is fixed at build time. If you insert more than `n` items, `n` in the formula grows and `p` climbs fast. You cannot grow the array in place: the positions depend on `m`, so you rebuild from the source of truth.

Why the live page shows m = 9,585,088 and not 9,585,059: at startup the lab sizes the filter with `n = max(rows in Postgres, EXPECTED_ELEMENTS)`. Inserts made earlier pushed the row count just over 1,000,000.

> **In one line:** choose n and p; the math gives about 10 bits per item and k = 7.

**Checkpoint:** use the formula to predict the FP rate if you insert 3M names into this filter. (PLAN.md has a row for this. Predict before you try it.)

---

## 5. The hashing trick

Running 7 different hash functions per name is slow. The lab hashes **once** and derives all k positions from that one hash. This is **double hashing** (Kirsch and Mitzenmacher, 2006).

1. `digest = SHA-256(username as UTF-8)`, which is 32 bytes.
2. `h1` = bytes 0–7 read as a big-endian `u64`.
3. `h2` = bytes 8–15 read as a big-endian `u64`. If `h2` is 0, use 1, so all k positions are not the same bit.
4. For `i = 0 … k−1`: `pos_i = (h1 + i·h2) mod m`.

The sum is done in `u128` (`positions_from` in `filter.rs`), so `h1 + i·h2` never overflows before the `mod`.

Worked example, from the unit test, `user_000001` with m = 9,585,059:

```
digest = c284b4f08f57ee7c f516800050163bf1 ee1ddac1...
h1     = 14,016,526,885,573,881,468      (bytes 0-7)
h2     = 17,660,443,727,611,968,497      (bytes 8-15)

i=0  (h1 + 0·h2) mod m = 6,893,257
i=1  (h1 + 1·h2) mod m = 3,761,804
i=2  ...               =   630,351
i=3                    = 7,083,957
i=4                    = 3,952,504
i=5                    =   821,051
i=6                    = 7,274,657
```

Stage 3 on the page redoes this sum with BigInt in your browser and checks it against the server.

The only thing the hash has to be is **well spread**: every bit equally likely. SHA-256 is more than enough. Production filters often use faster non-crypto hashes such as MurmurHash or xxHash.

> **In one line:** one strong hash, split in two, gives k positions with one formula.

**Checkpoint:** why does the code replace `h2 = 0` with 1?

---

## 6. Why you cannot delete

To "delete" a name you would clear its k bits. But those bits are **shared**:

```
"ana" -> 10, 8, 6
"bob" -> 10, 1, 8      <- bits 10 and 8 are shared

delete "ana" by clearing 10, 8, 6
check  "bob" -> bits 10 and 8 are now 0 -> "definitely not added"   WRONG
```

Clearing a bit can turn a real member into a false **negative**. That breaks the one promise the filter makes (part 3).

**Fixes, each with a cost:**

- **Leave the bits set.** A deleted user's name becomes a false positive: the filter says "maybe", the DB finds no row, and the answer is still right. It costs one extra DB query. For usernames this is the normal choice.
- **Counting Bloom filter:** each slot is a small counter (often 4 bits), not one bit. Insert adds 1, delete subtracts 1. It takes about 4× the memory.
- **Cuckoo filter:** stores small fingerprints and supports delete, with similar or better space at low FP rates.
- **Rebuild** from the source of truth, on a schedule or when a size limit is reached.

This lab never clears a bit. When you insert, the note says so: bits only go from 0 to 1.

> **In one line:** shared bits mean clearing one can erase other names.

**Checkpoint:** predict what happens to search results for names that shared a bit with a "deleted" name. (PLAN.md failure table, row 5.)

---

## 7. How this lab builds it

### Code map

| File | Job |
|---|---|
| `server/src/filter.rs` | `BloomFilter`: the pure data structure. Sizing, hashing, `insert`, `check`, `window`. No I/O. |
| `server/src/lab.rs` | `BloomLab`: every rule in the brief. Init phases, the search decision, insert order, metrics, demos. |
| `server/src/store.rs` | The `UsernameStore` seam. `PgStore` (Postgres) for real, `MemStore` (in memory) for tests. |
| `server/src/api.rs` | HTTP routes. Validates input (1–128 characters, no NUL), then calls `BloomLab`. |
| `viz/` | The page: shows every step with real numbers. |

The full design (types, locking, the store seam) is in `PLAN.md` under "Design".

### Startup

```
checking  ->  seeding  ->  building  ->  ready
```

1. **checking:** count the rows in Postgres.
2. **seeding:** if there are fewer than 1M rows, bulk-load `user_000001 … user_1000000` with `COPY`.
3. **building:** size the filter from the row count, then read every name in pages of 50,000 (keyset paging: `WHERE id > last ORDER BY id`) and insert each one.
4. **ready:** every API call works. Before this, calls return 503 "Bloom filter not ready".

The filter lives **only in memory**. A restart rebuilds it from Postgres, the source of truth.

### Search: the six pipeline steps

```mermaid
flowchart LR
  A[1 Input] --> B[2 Hash: SHA-256 -> h1, h2]
  B --> C[3 Positions: h1 + i·h2 mod m]
  C --> D{4 Bit check}
  D -- any 0 --> F[6 AVAILABLE<br/>DB skipped]
  D -- all 1 --> E[5 Postgres:<br/>SELECT 1 ... LIMIT 1]
  E -- row found --> G[6 TAKEN]
  E -- no row --> H[6 FALSE POSITIVE]
```

- The bit check reads all k values, so the page can show each one. The verdict uses the **first 0**.
- `SELECT 1 FROM usernames WHERE username = $1 LIMIT 1` runs **only** when all bits are 1.
- Metrics count each search: lookups, DB queries run, DB queries skipped, false positives, average times.

### Insert: database first

1. Write the row to Postgres.
2. Only if that succeeds, set the bits.

If the order were reversed and the DB write failed, the filter would hold bits for a name that does not exist. That is harmless (one more possible false positive) but wrong.

The chosen order has its own small gap: between the commit and setting the bits, a search can still say AVAILABLE for a name that was just taken. It lasts a moment, and a second insert of that name still gets 409, because the unique constraint decides.

A duplicate name returns 409 and leaves the filter unchanged.

### The two demos

- **Hunt false positive:** make random names `fp_probe_…`, keep the first one the filter calls "maybe" that Postgres does not have. It tries up to 5,000 times. At about 1% you expect around 100 attempts.
- **Time both paths:** time N lookups straight to Postgres, then N lookups through the filter first. For absent names the Bloom path skips the database almost every time.

Both probe the filter directly, so they do not inflate the live metrics.

> **In one line:** the filter is an in-memory gate rebuilt from Postgres. Postgres stays the truth.

**Checkpoint:** why does insert write to Postgres before it sets any bit?

---

## 8. Reading the page

Open http://localhost:8002/ after `make up`.

| On screen | What it is |
|---|---|
| **Route map** (top) | The whole filter as one line, from 0 to m. The name is the yellow dot; 7 route lines run to 7 numbered **balls** at their true positions. |
| **Ball number** | `i`, which of the k positions this is (0–6). Hover a ball for its bit position. |
| **Colours** | grey = 0 unset, green = 1 set, amber = being read, red = the 0 that ended the check, light green = just set by an insert. |
| **Pipeline** (left) | The six steps as stations on one line. Each step shows its real numbers. |
| **Replay bar** | Step back and forward through the search (or use ← → Home End). |
| **Bit card** (right) | 16,000 real bits around the current position, one dot each. A **daub** (a big translucent circle) marks each called bit. |
| **Window a–b of m** | Which slice of the filter the bit card shows. The yellow band on the route map is the same slice. |
| **Facts and live metrics** | n, m, k, p, and the running counters. |

---

## 9. In real systems

**Where Bloom filters show up**

- **LSM-tree databases** (Cassandra, HBase, RocksDB, LevelDB): one filter per on-disk file. A read checks the filter first and skips files that cannot hold the key. This saves disk reads.
- **CDN caches:** cache an object only on its second request. A filter remembers what has been requested once, so one-hit wonders do not fill the cache.
- **Postgres** ships a `bloom` index extension (contrib) for many-column equality filters.
- **Redis** has Bloom and Cuckoo filters through the RedisBloom module.
- **Web crawlers:** "have I already queued this URL?" across billions of URLs.

**Pick the right tool**

| Need | Use | Trade-off |
|---|---|---|
| exact membership, small set | hash set | exact, but memory grows with item size |
| "definitely not" fast, huge set, no deletes | **Bloom filter** | false positives, no delete |
| same, with deletes | counting Bloom or cuckoo filter | more memory (counting) or more complex inserts (cuckoo) |
| "how many distinct?" | HyperLogLog | counts distinct items; cannot answer membership |

> **In one line:** use a Bloom filter in front of an expensive lookup when most answers are "no".

---

## 10. Where the filter lives, and running many servers

### Where it lives

**In this lab:** inside the app server's own memory. It is a field in `BloomLab` (`state: RwLock<State>` in `server/src/lab.rs`). It is built from Postgres at startup and lost on restart, which is fine: it gets rebuilt.

**In general, there are three places:**

| Where | Check speed | Cost |
|---|---|---|
| **In-process** (each app server's memory) | nanoseconds, no network | every server builds its own copy; inserts must reach every copy |
| **Shared service** (Redis with RedisBloom: `BF.ADD`, `BF.EXISTS`) | about 0.2–1 ms network hop | one copy, one place to update; Redis becomes a dependency |
| **Inside the database** (Cassandra and RocksDB keep one per on-disk file) | internal | not under your control; saves disk reads, not app queries |

Size is not the problem: 1M names is about 1.2 MB, so 5 copies is nothing. **Keeping the copies in sync** is the problem.

### Five servers, option A: each server keeps its own copy

```
          load balancer
   ┌────┬────┬────┬────┐
  S1   S2   S3   S4   S5      each has its own filter in memory
   └────┴────┴────┴────┘
          Postgres
```

**The danger.** A user signs up `darshan` through **S2**, and S2 sets its bits. S4 never hears about it. Someone asks S4 "is darshan free?". S4 sees a 0 and answers **AVAILABLE**, but the name is taken. That is a **false negative**: the one failure the filter must never cause.

**Fixes:**

- **Broadcast every insert.** After the DB commit, publish "added darshan" through Redis pub/sub, Kafka or Postgres `LISTEN/NOTIFY`, and every server sets the bits. A short lag window remains.
- **Change data capture.** A tool such as Debezium reads the DB log and feeds each server. This is more reliable than publishing from app code.
- **Fast startup.** Save the built bitmap as a snapshot (S3 or Redis). A new server loads it and replays inserts made after the snapshot, instead of scanning 1M rows.

### Five servers, option B: one shared filter in Redis

```
  S1..S5  ──BF.EXISTS / BF.ADD──>  Redis (RedisBloom)
     └──────────────────────────>  Postgres (truth)
```

- An insert is: DB commit, then `BF.ADD`. All 5 servers see it at once.
- If Redis is down, skip the filter and ask the DB directly. Answers stay correct, just slower.
- If `BF.ADD` fails after the commit, that one name can read as a false negative until the next rebuild.

### The safety net in both options

Whatever the filter says, the real sign-up **inserts into Postgres with a `UNIQUE` constraint** on `username`. A stale filter can only make the "is it free?" hint wrong for a moment. It can never give two users the same name.

**Which to pick:**

- Few inserts: local copies with insert broadcast. Checks are fastest, and the lag is harmless because of the safety net.
- Many inserts, or no lag allowed: RedisBloom.

> **In one line:** the filter is a hint; the database constraint is the guarantee.

**Checkpoint:** with 5 servers and local copies, which server can give a wrong "AVAILABLE", and what stops two users from getting the same name?

---

## 11. Interview cheat sheet

**Propose a Bloom filter when:**

- a lookup is expensive (disk, network, database),
- most lookups miss,
- a small false-positive rate is fine because a "maybe" falls through to the real check.

**Numbers to know:**

- about **10 bits per item** for 1% FP, with **k ≈ 7**
- 1M items at 1% is about **1.2 MB**
- each 10× better FP rate costs about **+4.8 bits per item**
- best fill is about **50%** of bits set

**Traps to name before they ask:**

- **It is not the truth.** Keep the source of truth; "maybe" must be confirmed.
- **No delete.** Say counting Bloom or cuckoo filter, or a rebuild.
- **Fixed size.** Plan for n up front. Growth means a rebuild, or a scalable Bloom filter (a chain of filters).
- **Cold start.** An in-memory filter must be rebuilt after a restart. Say how long that takes, and what happens while it builds (this lab returns 503).
- **Many servers.** Either each server builds its own copy and inserts are broadcast, or you keep one shared copy (for example RedisBloom). Keep the DB `UNIQUE` constraint as the real guarantee (part 10).
- **Write order.** Write the source of truth first, then the filter.

---

## 12. Check yourself

Answer without looking. Then check against the code and the running page.

1. Why does one 0 bit prove a name was never added?
2. Why does all 1s only mean "maybe"?
3. Where do the numbers m = 9,585,059 and k = 7 come from?
4. How does one SHA-256 hash become 7 positions?
5. Why can you not delete a name by clearing its bits?
6. In this lab, when does Postgres get queried, and when is it skipped?
7. Why does insert write to Postgres before setting bits?
8. Name two real systems that use Bloom filters, and what each saves.
9. With 5 app servers, where would you keep the filter, and how do inserts reach every copy?

Then:

- Fill in `WALKTHROUGH.md`.
- Write your predictions in the PLAN.md "Failure modes to inject" table **before** you run each one.
