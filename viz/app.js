// BloomLab page. Talks only to the documented API; every number shown comes from the server,
// except the BigInt re-computation in stage 3, which checks the server's positions in front of you.

const WINDOW_LIMIT = 16000;
const CELL = 4;
const COLS = 160; // 160 x 100 cells of 4 px = 16,000 bits
const ROWS = WINDOW_LIMIT / COLS;
const GUTTER = 6; // room for edge markers on both sides
const LANE = 25; // bits per zoomed lane, the position sits in the middle
const STEP_MS = 140; // brief: steps reveal 120-160 ms apart
const INSPECT_MS = 280; // brief: each bit amber for 280 ms
const FLASH_MS = 300; // brief: flipped bits flash green for 300 ms

const css = getComputedStyle(document.documentElement);
const COLORS = {
  0: css.getPropertyValue("--b0").trim(),
  1: css.getPropertyValue("--b1").trim(),
  inspect: css.getPropertyValue("--bi").trim(),
  fail: css.getPropertyValue("--bz").trim(),
  insert: css.getPropertyValue("--bj").trim(),
  ink: css.getPropertyValue("--ink").trim(),
};
const REDUCED = matchMedia("(prefers-reduced-motion: reduce)").matches;

const $ = (id) => document.getElementById(id);
// Waits are pacing, not motion: reduced motion keeps them so each step stays readable.
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const fmt = (n) => (n == null ? "n/a" : Number(n).toLocaleString("en-US"));
const fixed = (v, d = 2) => (v == null ? "n/a" : Number(v).toFixed(d));
/** Text with every number set in the mono face, so figures never fall back to the prose font. */
const withNums = (text) => text.split(/(\b\d[\d,.]*\b)/).map((part, i) => (i % 2 ? el("span", "num", part) : part));

/** Element with a class and children (strings become text nodes, never HTML). */
function el(tag, cls, ...kids) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  e.append(...kids.filter((k) => k != null));
  return e;
}

const state = {
  m: 0,
  k: 0,
  offset: 0,
  bits: new Uint8Array(0), // one 0/1 per bit of the current window
  highlight: new Map(), // global position -> "inspect" | "fail" | "insert"
  positions: [],
  marks: [], // per position: "" | "inspect" | "v1" | "zero" | "unchecked" | "flash"
  focusIdx: 0,
  token: 0, // bumped by every new action; a running animation stops when it changes
  ring: null, // global position of the bit being read; drawn as a ring on the grid
  ringGrow: 0, // 1 = ring just placed (wide), 0 = settled on the cell
  winSeq: 0, // only the newest window request may draw
  name: "", // the username at the terminus of the route map
};

const canvas = $("dots");
const W = COLS * CELL + GUTTER * 2;
const H = ROWS * CELL;
// The backing store follows the screen's pixel density (at most 3x), so bits stay round.
const density = Math.min(window.devicePixelRatio || 1, 3);
Object.assign(canvas, { width: W * density, height: H * density });
canvas.style.width = W + "px";
const ctx = canvas.getContext("2d");
ctx.scale(density, density);
const lookup = $("lookup");
const nameInput = lookup.elements.username;

// ---------- API ----------

function toast(message, kind = "info") {
  const t = el("div", `toast ${kind}`, message);
  $("toasts").appendChild(t);
  setTimeout(() => t.remove(), 5000);
}

// h1 and h2 are u64 and can pass 2^53, so they are turned into strings before parsing.
const parseReply = (raw) => {
  try {
    return JSON.parse(raw.replace(/"(h[12])"\s*:\s*(\d+)/g, '"$1":"$2"'));
  } catch {
    return {}; // an error page that is not JSON
  }
};
/** One call to the server. A payload makes it a POST; an error reply becomes a thrown Error. */
async function request(path, payload) {
  const init = payload && { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) };
  const reply = await fetch(path, init);
  const data = parseReply(await reply.text());
  if (reply.ok) return data;
  throw new Error(data.detail || reply.statusText || `HTTP ${reply.status}`);
}

/** Bits [offset, offset+limit) as one 0/1 per entry. Packing is LSB first (PLAN.md). */
async function fetchBits(offset, limit) {
  const d = await request(`/api/bits?offset=${Math.max(0, Math.floor(offset))}&limit=${limit}`);
  const raw = atob(d.bits);
  const out = new Uint8Array(Math.max(0, d.limit));
  for (let j = 0; j < out.length; j++) out[j] = (raw.charCodeAt(j >> 3) >> (j & 7)) & 1;
  return { offset: d.offset, total: d.total_bits, bits: out };
}

// ---------- bit grid ----------

// A mark (lane/ball state) to its COLORS key.
const MARK_COLOR = { inspect: "inspect", v1: 1, zero: "fail", flash: "insert" };

function drawGrid() {
  ctx.clearRect(0, 0, W, H);
  const half = CELL / 2;
  const at = (i) => [GUTTER + (i % COLS) * CELL + half, Math.floor(i / COLS) * CELL + half];
  // Dauber circles under every called bit in view, so the dots around it keep their own colour.
  // The bit being read lands with a short settle.
  state.positions.forEach((pos, idx) => {
    if (pos < state.offset || pos >= state.offset + state.bits.length) return;
    const kind = MARK_COLOR[state.marks[idx]];
    if (kind == null && pos !== state.ring) return;
    const grow = pos === state.ring ? state.ringGrow : 0;
    const [x, y] = at(pos - state.offset);
    const r = CELL * 4.75 * (1 + 1.2 * grow); // about 38 px across once settled
    const fade = 1 - 0.6 * grow;
    ctx.fillStyle = COLORS[kind ?? "inspect"];
    ctx.globalAlpha = 0.22 * fade; // soft spread of ink around the daub
    ctx.beginPath();
    ctx.arc(x, y, r + 5, 0, Math.PI * 2);
    ctx.fill();
    ctx.globalAlpha = 0.55 * fade;
    ctx.beginPath();
    ctx.arc(x, y, r, 0, Math.PI * 2);
    ctx.fill();
    ctx.globalAlpha = 1;
    if (pos === state.ring) {
      ctx.lineWidth = 2;
      ctx.strokeStyle = COLORS.ink;
      ctx.stroke();
    }
  });
  // One path per colour: 16,000 arcs batched into a handful of fills.
  const groups = new Map();
  for (let i = 0; i < state.bits.length; i++) {
    const kind = state.highlight.get(state.offset + i) ?? state.bits[i];
    if (!groups.has(kind)) groups.set(kind, []);
    groups.get(kind).push(i);
  }
  for (const [kind, idxs] of groups) {
    const r = kind === 0 ? 1.05 : 1.6;
    ctx.fillStyle = COLORS[kind];
    ctx.beginPath();
    for (const i of idxs) {
      const [x, y] = at(i);
      ctx.moveTo(x + r, y);
      ctx.arc(x, y, r, 0, Math.PI * 2);
    }
    ctx.fill();
  }
  // Positions outside the window: a marker on the left edge (before it) or right edge (after it).
  const end = state.offset + state.bits.length;
  state.positions.forEach((pos, idx) => {
    if (pos >= state.offset && pos < end) return;
    const kind = state.highlight.get(pos);
    ctx.fillStyle = COLORS[kind === "fail" || kind === "insert" ? kind : "inspect"];
    ctx.fillRect(pos < state.offset ? 0 : W - GUTTER + 2, 4 + idx * (CELL + 4), 4, CELL);
  });
}

function ringAt(pos) {
  state.ring = pos;
  state.ringGrow = REDUCED ? 0 : 1;
  drawGrid();
  if (REDUCED) return;
  const start = performance.now();
  const tick = (now) => {
    if (state.ring !== pos) return;
    const t = Math.min(1, (now - start) / 320);
    state.ringGrow = (1 - t) ** 3; // ease-out: fast close, soft landing
    drawGrid();
    if (t < 1) requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

async function loadWindow(offset = state.offset) {
  const seq = ++state.winSeq;
  const w = await fetchBits(offset, WINDOW_LIMIT);
  if (seq !== state.winSeq) return;
  state.offset = w.offset;
  state.m = w.total;
  state.bits = w.bits;
  const shown = { from: w.offset, to: Math.min(w.total, w.offset + w.bits.length), size: w.total };
  for (const [id, n] of Object.entries(shown)) $(id).textContent = fmt(n);
  drawGrid();
  drawRulerWindow();
}

// Put the position in the middle row and middle column of the grid, not at the start of a row.
const offsetCenteredOn = (pos) =>
  Math.min(Math.max(0, state.m - WINDOW_LIMIT), Math.max(0, pos - (ROWS / 2) * COLS - COLS / 2));

// ---------- ruler: the whole filter at once ----------

function drawRulerWindow() {
  if (!state.m) return;
  const w = $("ruler-window");
  w.style.left = `${(state.offset / state.m) * 100}%`;
  w.style.width = `${(Math.min(WINDOW_LIMIT, state.m) / state.m) * 100}%`;
}

// Route lines on the map, one per called bit, coloured by what the bit check found so far.
// Bit-state colours lifted for the dark hall ground (style.css --lit-*); same meanings as the legend.
const lit = (name) => css.getPropertyValue(`--lit-${name}`).trim();
const ROUTE = { "": lit("idle"), inspect: lit("bi"), v1: lit("b1"), zero: lit("bz"), flash: css.getPropertyValue("--bj").trim(), unchecked: css.getPropertyValue("--hall-line").trim() };
const BALL_R = parseFloat(css.getPropertyValue("--ball")) / 2; // balls stay fully on the trunk
const SVG_NS = "http://www.w3.org/2000/svg";
// A ball's x in pixels, held inside the trunk so the first and last balls never hang off its ends.
const stopX = (pct, w) => Math.min(w - BALL_R, Math.max(BALL_R, pct * w));
// Height of a route's horizontal run: 10 to 96 px down the map, one level per route.
const routeLevel = (j, k) => (k === 1 ? 50 : 10 + (86 * j) / (k - 1));

function drawRoutes() {
  const svg = $("routes");
  const track = $("map-track");
  const w = track.clientWidth;
  svg.setAttribute("viewBox", `0 0 ${w} ${svg.clientHeight}`);
  const ruler = $("ruler");
  const trunkY = ruler.offsetTop + ruler.offsetHeight / 2;
  $("terminus-name").textContent = state.name || "no name yet";
  $("terminus-name").title = state.name || "";
  // Lines leave from the centre of the terminus dot, wherever the layout put it.
  const dot = document.querySelector(".terminus-dot").getBoundingClientRect();
  const box = track.getBoundingClientRect();
  const sx = dot.left + dot.width / 2 - box.left;
  const sy = dot.top + dot.height / 2 - box.top;
  const route = (x, level) => {
    const fan = Math.min(60, (x - sx) * 0.4);
    const r = Math.max(2, Math.min(16, (x - sx - fan) / 2));
    return `M${sx} ${sy} C${sx + fan / 2} ${sy} ${sx + fan / 2} ${level} ${sx + fan} ${level} H${Math.max(sx + fan, x - r)} Q${x} ${level} ${x} ${level + r} V${trunkY}`;
  };
  const path = (d, stroke) => {
    const p = document.createElementNS(SVG_NS, "path");
    p.setAttribute("d", d);
    p.setAttribute("stroke", stroke);
    return p;
  };
  if (!state.m || !state.positions.length) {
    // Idle: k unlit lines to k blank stops, spaced evenly. No position is invented, none is numbered.
    const k = state.k;
    if (!k) return svg.replaceChildren();
    const lines = Array.from({ length: k }, (_, j) => {
      return path(route(stopX((k - j) / (k + 1), w), routeLevel(j, k)), ROUTE.unchecked);
    });
    const stops = Array.from({ length: k }, (_, j) => {
      const c = document.createElementNS(SVG_NS, "circle");
      c.setAttribute("cx", stopX((j + 1) / (k + 1), w));
      c.setAttribute("cy", trunkY);
      c.setAttribute("r", 9);
      c.setAttribute("class", "ghost-stop");
      return c;
    });
    const prompt = `Search a name to call its ${k} bits`;
    // Terminus above the trunk (phone): the name slot is free and the routes fill the space below it.
    if (sy < 0) {
      $("terminus-name").textContent = prompt;
      return svg.replaceChildren(...lines, ...stops);
    }
    const hint = document.createElementNS(SVG_NS, "text");
    hint.setAttribute("x", sx + 70);
    hint.setAttribute("y", 4);
    hint.setAttribute("class", "map-hint");
    hint.append(`Search a name to call its `, Object.assign(document.createElementNS(SVG_NS, "tspan"), { textContent: String(k) }), " bits");
    hint.lastElementChild.setAttribute("class", "num");
    return svg.replaceChildren(...lines, ...stops, hint);
  }
  // Farthest stop takes the highest track, so the lines nest instead of crossing.
  const order = state.positions.map((pos, i) => [pos, i]).sort((a, b) => b[0] - a[0]);
  const k = order.length;
  const paths = order.map(([pos, i], j) => {
    const p = path(route(stopX(pos / state.m, w), routeLevel(j, k)), ROUTE[state.marks[i] || ""]);
    if (pos === state.ring) p.setAttribute("stroke-width", "5.5");
    return { current: pos === state.ring, p };
  });
  // The current route draws last, on top.
  paths.sort((a, b) => a.current - b.current);
  svg.replaceChildren(...paths.map(({ p }) => p));
}

function drawMap() {
  drawRoutes();
  const ruler = $("ruler");
  ruler.querySelectorAll(".ruler-mark").forEach((n) => n.remove());
  // Balls closer than one ball width would overlap: each takes the row (trunk or raised) with more room.
  const order = state.positions.map((pos, i) => [pos, i]).sort((a, b) => a[0] - b[0]);
  const raised = new Set();
  const rw = ruler.clientWidth;
  const last = [null, null]; // right-most ball so far on the trunk row and the raised row
  // One ball + 4 px breathing room; the current ball is scaled and ringed, so it needs 12 px more.
  const gap = BALL_R * 2 + 4;
  const room = (row, x, cur) => (last[row] ? x - last[row].x - (cur || last[row].cur ? 12 : 0) : Infinity);
  for (const [pos, i] of order) {
    const x = stopX(pos / state.m, rw);
    const cur = pos === state.ring;
    const row = room(0, x, cur) >= gap || room(0, x, cur) >= room(1, x, cur) ? 0 : 1;
    if (row) raised.add(i);
    last[row] = { x, cur };
  }
  state.positions.forEach((pos, i) => {
    const b = el("button", `ruler-mark ${state.marks[i] || ""}`);
    if (raised.has(i)) b.classList.add("raised");
    if (state.ring === pos) b.classList.add("current");
    b.type = "button";
    b.style.left = `${stopX(pos / state.m, ruler.clientWidth)}px`;
    b.title = `i=${i}: bit ${fmt(pos)}`;
    b.setAttribute("aria-label", `Show position ${i}, bit ${fmt(pos)}`);
    b.appendChild(el("span", null, String(i)));
    b.addEventListener("click", () => focusOn(i));
    ruler.appendChild(b);
  });
}

function setMark(i, kind) {
  state.marks[i] = kind;
  drawMap();
}

async function focusOn(i) {
  if (!state.positions.length) return;
  state.focusIdx = i;
  await loadWindow(offsetCenteredOn(state.positions[i]));
  ringAt(state.positions[i]);
  drawMap();
}

// ---------- stats ----------

function updateStats(s) {
  const f = s.filter || {};
  const m = s.metrics || {};
  state.m = f.m ?? state.m;
  state.k = f.k ?? state.k;
  const facts = { rows: fmt(s.database_count), n: fmt(f.n), m: fmt(f.m), k: f.k ?? "n/a", p: f.p == null ? "n/a" : `${fixed(f.p * 100)}%` };
  for (const [key, text] of Object.entries(facts)) document.querySelector(`[data-fact="${key}"]`).textContent = text;
  $("ones").textContent = fmt(f.bits_set);
  $("fill").textContent = fixed(f.occupancy_percent);
  $("ruler-total").textContent = fmt(f.m);
  $("ruler-end").textContent = fmt(f.m);
  const rows = [
    ["Total lookups", m.total_lookups],
    ["DB queries run", m.db_queries],
    ["DB queries skipped", m.db_skipped],
    ["False positives", m.false_positives],
    ["Avg bloom ms", fixed(m.avg_bloom_ms, 4)],
    ["Avg DB ms", fixed(m.avg_db_ms, 4)],
    ["Occupancy %", fixed(f.occupancy_percent)],
  ];
  $("tallies").replaceChildren(...rows.flatMap(([label, v]) => [el("dt", null, label), el("dd", null, typeof v === "number" ? fmt(v) : v)]));
}

const refreshStats = async () => updateStats(await request("/api/stats"));

// ---------- pipeline stages ----------

const stage = (n) => document.querySelector(`.stage[data-stage="${n}"]`);
const body = (n) => stage(n).querySelector(".stage-body");

function setStage(n, status, ...children) {
  const s = stage(n);
  s.classList.remove("pending", "active", "done", "skipped");
  s.classList.add(status);
  if (children.length) {
    const b = body(n);
    b.replaceChildren(...children);
    b.firstElementChild?.classList.add("reveal");
  }
}

const IDLE = [
  "SHA-256 turns the name into 32 bytes. The first 16 become two numbers, h1 and h2.",
  "k positions come from one formula: (h1 + i·h2) mod m, for i = 0 … k−1.",
  "Each position is one bit in the filter. A single 0 proves the name was never added.",
  "Only if every bit is 1 does the database get asked, to rule out a false positive.",
];

function resetPipeline() {
  for (let n = 1; n <= 6; n++) {
    stage(n).classList.remove("active", "done", "skipped");
    stage(n).classList.add("pending");
    if (n < 6) body(n).replaceChildren();
  }
  body(1).replaceChildren(el("p", "idle", "Type a username and press Check."));
  // Idle stages still teach: one line on what each step will do.
  IDLE.forEach((text, i) => body(i + 2).replaceChildren(el("p", "idle", ...withNums(text))));
  $("stamp").hidden = true;
  for (const id of ["timing", "why"]) $(id).textContent = "";
}

function nameView(name, sub) {
  const d = el("div", "name-big", name);
  d.appendChild(el("small", null, sub));
  return d;
}

/** Stage 2: the 32 digest bytes, with the two 8-byte slices that become h1 and h2. */
function hashView(d) {
  const wrap = el("div");
  const hex = d.digest_hex.match(/../g);
  const top = el("div", "bytes");
  hex.slice(0, 16).forEach((b, i) => top.appendChild(el("span", `byte ${i < 8 ? "h1" : "h2"}`, b)));
  const brackets = el("div", "brackets");
  for (const [label, val] of [["h1 · bytes 0–7", d.h1], ["h2 · bytes 8–15", d.h2]]) {
    const br = el("div", "bracket");
    br.append(el("span", null, label), el("b", null, BigInt(val).toLocaleString("en-US")));
    brackets.appendChild(br);
  }
  const rest = el("div", "bytes");
  hex.slice(16).forEach((b) => rest.appendChild(el("span", "byte rest", b)));
  rest.style.marginTop = "8px";
  wrap.append(
    top,
    brackets,
    rest,
    el("p", "bytes-caption", "Each 8-byte slice is read as a big-endian unsigned 64-bit number. Bytes 16–31 are not used."),
  );
  return wrap;
}

/** Stage 3: the formula, recomputed exactly with BigInt and checked against the server. */
function positionsView(d) {
  const wrap = el("div");
  const f = el("p", "formula-line");
  f.append("pos", el("sub", null, "i"), " = (h1 + i·h2) mod m ");
  f.appendChild(el("span", "m", `with m = ${fmt(state.m)}`));
  const table = el("table", "pos-table");
  const head = el("tr");
  head.append(el("th", null, "i"), el("th", "sum", "h1 + i·h2"), el("th", null, "mod m"));
  table.appendChild(head);
  const h1 = BigInt(d.h1);
  const h2 = BigInt(d.h2);
  const m = BigInt(state.m || 1);
  d.positions.forEach((pos, i) => {
    const sum = h1 + BigInt(i) * h2;
    const ok = sum % m === BigInt(pos);
    const tr = el("tr");
    const p = el("td", "pos", fmt(pos));
    if (!ok) p.classList.add("mismatch");
    tr.append(el("td", null, String(i)), el("td", "sum", sum.toLocaleString("en-US")), p);
    table.appendChild(tr);
  });
  wrap.append(f, table);
  return wrap;
}

/** Stage 4: one lane per position, 25 real bits around it, the middle one is the bit checked. */
async function fetchLanes(positions) {
  return Promise.all(
    positions.map(async (pos) => {
      const start = pos - Math.floor(LANE / 2);
      const w = await fetchBits(Math.max(0, start), LANE);
      return Array.from({ length: LANE }, (_, j) => {
        const g = start + j;
        return g < w.offset || g >= w.offset + w.bits.length ? null : w.bits[g - w.offset];
      });
    }),
  );
}

function lanesView(positions, lanes, centerValue) {
  const box = el("div", "lanes");
  positions.forEach((pos, i) => {
    const row = el("div", "lane");
    row.dataset.i = i;
    const strip = el("div", "strip");
    lanes[i].forEach((v, j) => {
      const c = el("i", "cell");
      if (j === Math.floor(LANE / 2)) {
        c.classList.add("center");
        // Search: the checked bit stays blank until stage 4 reaches it. Insert: show the old value.
        if (centerValue) c.classList.toggle("v1", centerValue(i) === 1);
        else c.classList.add("unknown");
      } else if (v == null) c.classList.add("pad");
      else if (v === 1) c.classList.add("v1");
      strip.appendChild(c);
    });
    row.append(el("span", "lane-i", `i=${i}`), el("span", "lane-pos", fmt(pos)), strip, el("span", "lane-v", "?"));
    box.appendChild(row);
  });
  return box;
}

const laneRow = (i) => document.querySelector(`.lane[data-i="${i}"]`);
const laneCenter = (i) => laneRow(i)?.querySelector(".cell.center");

function setLane(i, kind) {
  const row = laneRow(i);
  if (!row) return;
  const c = laneCenter(i);
  const v = row.querySelector(".lane-v");
  row.classList.remove("unchecked", "current");
  c.classList.remove("unknown", "inspect", "zero", "flash", "v1");
  v.classList.remove("ok", "bad");
  if (kind === "unknown") {
    c.classList.add("unknown");
    v.textContent = "?";
  } else if (kind === "inspect") {
    c.classList.add("inspect");
    v.textContent = "…";
  } else if (kind === "v1") {
    c.classList.add("v1");
    v.textContent = "1";
    v.classList.add("ok");
  } else if (kind === "zero") {
    c.classList.add("zero");
    v.textContent = "0";
    v.classList.add("bad");
  } else if (kind === "unchecked") {
    c.classList.add("unknown");
    row.classList.add("unchecked");
    v.textContent = "skipped";
  }
}

function gateView(d) {
  const gate = el("div", "gate");
  const skip = el("div", `branch skip${d.db_queried ? "" : " on"}`);
  skip.append(el("h4", null, "Any bit is ", el("span", "num", "0")), el("div", null, "A bit was 0: definitely not in the set"));
  const ask = el("div", `branch ask${d.db_queried ? " on" : ""}`);
  ask.append(el("h4", null, "Every bit is ", el("span", "num", "1"), ": maybe"));
  ask.appendChild(el("code", null, d.sql || "SELECT 1 FROM usernames WHERE username = $1 LIMIT 1"));
  if (d.db_queried) ask.appendChild(el("div", null, ...withNums(`found: ${d.db_found ? "yes" : "no"} · ${fixed(d.db_ms, 3)} ms`)));
  gate.append(skip, ask);
  return gate;
}

const BADGES = {
  taken: ["USERNAME TAKEN", "taken"],
  available: ["USERNAME AVAILABLE", "available"],
  false_positive: ["FALSE POSITIVE: filter said maybe, database said no", "fp"],
};

function showBadge(result) {
  const [text, cls] = BADGES[result];
  const b = $("stamp");
  b.className = `badge ${cls}`;
  b.textContent = text;
  b.hidden = false;
}

// ---------- actions ----------

function setBusy(on) {
  $("dock").classList.toggle("busy", on); // dim only: a newer search must still be clickable
}

function clearMarks() {
  state.highlight.clear();
  state.positions = [];
  state.marks = [];
  state.focusIdx = 0;
  drawMap();
}

// ---------- search as replayable steps ----------
// A search is split into steps: input, hash, positions, one step per bit read, the DB gate, the result.
// Every step can be rendered from scratch, so the replay bar can jump backwards as well as forwards.

const replay = { d: null, lanes: null, steps: [], idx: 0, views: {}, note: "", play: 0 };

const ICONS = {
  prev: '<svg viewBox="0 0 16 16" aria-hidden="true"><rect x="3" y="3" width="2" height="10"/><path d="M13 3 6 8l7 5z"/></svg>',
  next: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 3l7 5-7 5z"/><rect x="11" y="3" width="2" height="10"/></svg>',
  play: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4 2.5l9 5.5-9 5.5z"/></svg>',
  pause: '<svg viewBox="0 0 16 16" aria-hidden="true"><rect x="3.5" y="3" width="3" height="10"/><rect x="9.5" y="3" width="3" height="10"/></svg>',
  again: '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.2 9.5A5 5 0 1 0 4.6 4.4" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M2.5 1.8v4.4h4.4z"/></svg>',
};

const checkedCount = (d) => (d.first_zero_index == null ? d.positions.length : d.first_zero_index + 1);

function buildSteps(d) {
  const steps = [
    { stage: 1, text: `Input: the name ${d.username}` },
    { stage: 2, text: "Hash: SHA-256 gives 32 bytes, and bytes 0–15 become h1 and h2" },
    { stage: 3, text: `Positions: ${d.positions.length} bits from (h1 + i·h2) mod m` },
  ];
  for (let i = 0; i < checkedCount(d); i++) {
    steps.push({ stage: 4, bit: i, text: `Bit check: bit ${fmt(d.positions[i])} (i=${i}) is ${d.values[i]}` });
  }
  steps.push({
    stage: 5,
    text: d.db_queried ? "Database: every bit was 1, so Postgres is asked" : "Database: skipped, because a 0 bit already proved the name is absent",
  });
  steps.push({ stage: 6, text: `Result: ${BADGES[d.result][0]}` });
  return steps;
}

/** One sentence on why this result happened, in the mechanism's own terms. */
function explain(d) {
  const k = d.positions.length;
  if (d.result === "available") {
    return `Bit i=${d.first_zero_index} was never set by any name, so this name was never added. Postgres was not asked.`;
  }
  if (d.result === "taken") return `All ${k} bits were 1, and Postgres confirmed the row exists.`;
  return `All ${k} bits were already set by other names. The filter cannot tell whose bits they are, so it said maybe; Postgres said no.`;
}

function verdictLine(d) {
  const v = el("p", "verdict-line");
  if (d.first_zero_index == null) {
    v.append("All ", el("span", "o", el("span", "num", String(d.positions.length)), " bits are ", el("span", "num", "1")), ": the name is maybe in the set.");
  } else {
    v.append("Bit ", el("span", "num", `i=${d.first_zero_index}`), " is ", el("span", "z", el("span", "num", "0")), ": the name was never added.");
  }
  return v;
}

/** Stage bodies are built once per search and reused while scrubbing. */
function stageView(n) {
  const { d, lanes, views } = replay;
  if (!views[n]) {
    if (n === 1) views[n] = nameView(d.username, `${[...d.username].length} characters`);
    if (n === 2) views[n] = hashView(d);
    if (n === 3) views[n] = positionsView(d);
    if (n === 4) {
      views[n] = el("div", null, lanesView(d.positions, lanes), verdictLine(d));
    }
    if (n === 5) views[n] = gateView(d);
  }
  return views[n];
}

function laneKind(i, cur, inspecting) {
  const { d } = replay;
  const value = d.values[i] === 1 ? "v1" : "zero";
  if (cur.stage < 4) return "unknown";
  if (cur.stage > 4) return i < checkedCount(d) ? value : "unchecked";
  if (i < cur.bit) return value;
  if (i === cur.bit) return inspecting ? "inspect" : value;
  return "unknown";
}

/** Draw step idx from scratch. inspecting = the amber moment before a bit's value shows. */
async function renderStep(idx, inspecting = false) {
  const { d, steps } = replay;
  const cur = steps[idx];
  replay.idx = idx;

  for (let n = 1; n <= 6; n++) {
    let status = "pending";
    if (n < cur.stage || (n === cur.stage && n >= 5)) status = n === 5 && !d.db_queried ? "skipped" : "done";
    else if (n === cur.stage) status = "active";
    stage(n).classList.remove("pending", "active", "done", "skipped");
    stage(n).classList.add(status);
    if (n === 6) continue;
    const b = body(n);
    if (n <= cur.stage) {
      const view = stageView(n);
      if (b.firstChild !== view) {
        b.replaceChildren(view);
        view.classList.remove("reveal");
        void view.offsetWidth; // restart the reveal when a stage comes back into view
        view.classList.add("reveal");
      }
    } else if (!b.firstChild?.classList?.contains("idle")) {
      b.replaceChildren(el("p", "idle", ...withNums(IDLE[n - 2])));
    }
  }

  // Stage 4: lanes, ruler marks and the grid all show the same state.
  state.highlight.clear();
  d.positions.forEach((pos, i) => {
    const kind = laneKind(i, cur, inspecting);
    if (cur.stage >= 4) setLane(i, kind);
    state.marks[i] = kind === "unknown" ? "" : kind;
    if (kind === "inspect") state.highlight.set(pos, "inspect");
    if (kind === "zero") state.highlight.set(pos, "fail");
  });
  if (cur.stage >= 4) {
    laneRow(cur.stage === 4 ? cur.bit : -1)?.classList.add("current");
    const verdict = replay.views[4].querySelector(".verdict-line");
    verdict.hidden = !(cur.stage > 4 || (cur.bit === checkedCount(d) - 1 && !inspecting));
  }

  const done = cur.stage === 6;
  $("stamp").hidden = !done;
  if (done) showBadge(d.result);
  $("why").replaceChildren(...(done ? withNums(explain(d)) : []));
  const timing = `bloom ${fixed(d.bloom_ms, 4)} ms · DB ${d.db_queried ? `${fixed(d.db_ms, 3)} ms` : "skipped"}`;
  $("timing").replaceChildren(...(done ? withNums(replay.note ? `${replay.note} · ${timing}` : timing) : []));

  updateReplayBar();

  if (cur.stage === 4) {
    const pos = d.positions[cur.bit];
    state.focusIdx = cur.bit;
    const target = offsetCenteredOn(pos);
    if (state.ring !== pos) {
      if (target !== state.offset) await loadWindow(target);
      ringAt(pos);
    } else drawGrid();
  } else if (cur.stage < 4) {
    state.ring = null;
    drawGrid();
  } else drawGrid();
  drawMap();
}

function updateReplayBar() {
  const { idx, steps } = replay;
  const last = steps.length - 1;
  const range = $("replay-range");
  range.max = String(last);
  range.value = String(idx);
  range.setAttribute("aria-valuetext", steps[idx].text);
  $("replay-step").textContent = `${idx + 1} / ${steps.length}`;
  $("replay-caption").replaceChildren(...withNums(steps[idx].text));
  $("replay-prev").disabled = idx === 0;
  $("replay-next").disabled = idx === last;
  const playing = replay.playing;
  const btn = $("replay-play");
  const mode = playing ? "pause" : idx === last ? "again" : "play";
  if (btn.dataset.mode !== mode) {
    btn.dataset.mode = mode;
    btn.innerHTML = ICONS[mode];
    btn.setAttribute("aria-label", { pause: "Pause", again: "Replay from the start", play: "Play" }[mode]);
  }
  // Announce steps when someone steps by hand; stay quiet during playback.
  $("replay-caption").setAttribute("aria-live", playing ? "off" : "polite");
}

/** Play from step `from` to the end. Resolves true if it reached the end without being stopped. */
async function play(from) {
  const token = ++replay.play;
  const live = () => token === replay.play;
  replay.playing = true;
  try {
    for (let i = from; i < replay.steps.length; i++) {
      if (replay.steps[i].bit != null) {
        await renderStep(i, true);
        await sleep(INSPECT_MS);
        if (!live()) return false;
      }
      await renderStep(i);
      await sleep(STEP_MS);
      if (!live()) return false;
    }
    return true;
  } finally {
    if (live()) {
      replay.playing = false;
      updateReplayBar();
    }
  }
}

function pause() {
  replay.play++;
  replay.playing = false;
  updateReplayBar();
}

function stopReplay() {
  replay.play++;
  replay.playing = false;
  replay.d = null;
  $("replay").hidden = true;
}

function stepTo(idx) {
  if (!replay.d) return;
  pause();
  renderStep(Math.min(Math.max(0, idx), replay.steps.length - 1));
}

function wireReplay() {
  $("replay-prev").innerHTML = ICONS.prev;
  $("replay-next").innerHTML = ICONS.next;
  $("replay-prev").addEventListener("click", () => stepTo(replay.idx - 1));
  $("replay-next").addEventListener("click", () => stepTo(replay.idx + 1));
  $("replay-range").addEventListener("input", (e) => stepTo(Number(e.target.value)));
  $("replay-play").addEventListener("click", () => {
    if (replay.playing) return pause();
    play(replay.idx === replay.steps.length - 1 ? 0 : replay.idx + 1);
  });
  // ←/→ step, Home/End jump, anywhere except while typing (the slider handles its own keys).
  document.addEventListener("keydown", (e) => {
    if (!replay.d || e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.target.closest("input, textarea, select")) return;
    const moves = { ArrowLeft: replay.idx - 1, ArrowRight: replay.idx + 1, Home: 0, End: replay.steps.length - 1 };
    if (!(e.key in moves)) return;
    e.preventDefault();
    stepTo(moves[e.key]);
  });
}

async function runSearch(username, note = "") {
  const token = ++state.token;
  const live = () => token === state.token;
  setBusy(true);
  try {
    if (!state.m) await refreshStats();
    const d = await request("/api/search", { username });
    const lanes = await fetchLanes(d.positions);
    if (!live()) return;
    stopReplay();
    resetPipeline();
    Object.assign(replay, { d, lanes, steps: buildSteps(d), idx: 0, views: {}, note });
    state.positions = d.positions;
    state.marks = d.positions.map(() => "");
    state.ring = null;
    state.name = d.username;
    $("called").textContent = d.positions.map(fmt).join(", ");
    $("replay").hidden = false;
    await play(0);
    if (live()) await refreshStats(); // the search already ran on the server, even if the replay was paused
  } catch (e) {
    if (live()) toast(e.message, "error");
  } finally {
    if (live()) setBusy(false);
  }
}

/** The typed name, or "" after telling the user to type one. */
function typedName() {
  const name = nameInput.value.trim();
  if (name) return name;
  nameInput.focus();
  toast("Enter a username first", "error");
  return "";
}

async function addName() {
  const name = typedName();
  if (!name) return;
  const token = ++state.token;
  const live = () => token === state.token;
  setBusy(true);
  try {
    const r = await request("/api/insert", { username: name });
    const lanes = await fetchLanes(r.positions);
    if (!live()) return;
    stopReplay();
    resetPipeline();
    state.highlight.clear();
    state.positions = r.positions;
    state.marks = r.positions.map(() => "v1");
    state.name = name;
    $("called").textContent = r.positions.map(fmt).join(", ");
    const flipped = r.positions.map((_, i) => r.previous[i] === 0 && r.now[i] === 1);
    const flips = flipped.filter(Boolean).length;

    setStage(1, "done", nameView(name, "added"));
    setStage(2, "done", el("p", "idle", "Same SHA-256 double hashing as a search."));
    setStage(3, "done", el("p", "formula-line", r.positions.map(fmt).join(" · ")));
    // Lanes show the bits as they were before the insert, then the flipped ones flash.
    setStage(4, "active", lanesView(r.positions, lanes, (i) => r.previous[i]));
    r.positions.forEach((_, i) => {
      const v = laneRow(i).querySelector(".lane-v");
      v.textContent = flipped[i] ? "0 → 1" : "was 1";
      v.classList.toggle("ok", flipped[i]);
    });
    const first = flipped.indexOf(true);
    state.focusIdx = first < 0 ? 0 : first;
    r.positions.forEach((pos, i) => {
      if (!flipped[i]) return;
      state.highlight.set(pos, "insert");
      state.marks[i] = "flash";
      laneCenter(i).classList.add("flash");
    });
    drawMap();
    await loadWindow(offsetCenteredOn(r.positions[state.focusIdx]));
    ringAt(r.positions[state.focusIdx]);
    await sleep(FLASH_MS);
    if (!live()) return;
    r.positions.forEach((pos, i) => {
      state.highlight.delete(pos);
      laneCenter(i).classList.remove("flash");
      laneCenter(i).classList.add("v1");
    });
    state.marks = r.positions.map(() => "v1");
    drawMap();
    drawGrid();
    setStage(4, "done");
    setStage(5, "done", el("p", "idle", "The row was written to Postgres first; only then were the bits set."));
    $("timing").replaceChildren(...withNums(`${flips} of ${r.positions.length} bits flipped 0 → 1. Bits are never cleared, which is why a Bloom filter cannot delete.`));
    setStage(6, "done");
    toast(`Added ${name}`);
    await refreshStats();
  } catch (e) {
    if (live()) toast(e.message, "error");
  } finally {
    if (live()) setBusy(false);
  }
}

async function huntFalsePositive() {
  setBusy(true);
  try {
    const { username, attempts } = await request("/api/demo/false-positive", {});
    nameInput.value = username;
    await runSearch(username, `found after ${attempts} attempts`);
  } catch (error) {
    setBusy(false);
    toast(error.message, "error");
  }
}

/** kind is "existing" or "absent": the two sample-name routes. */
function sampleName(kind) {
  return request(`/api/demo/random-${kind}`).then(
    ({ username }) => {
      nameInput.value = username;
      nameInput.focus();
    },
    (error) => toast(error.message, "error"),
  );
}

async function timeBothPaths() {
  const username = typedName();
  if (!username) return;
  const panel = $("race");
  const runs = 50;
  panel.hidden = false;
  panel.textContent = `Timing ${runs} lookups down each path…`;
  let timed;
  try {
    timed = await request("/api/demo/benchmark", { username, iterations: runs });
  } catch (error) {
    panel.hidden = true;
    return toast(error.message, "error");
  }
  const paths = [["Direct DB", timed.direct_db_avg_ms, "db"], ["Bloom path", timed.bloom_path_avg_ms, "bloom"]];
  const slowest = Math.max(...paths.map(([, ms]) => ms)) || 1;
  const rows = paths.map(([label, ms, kind]) => {
    const bar = el("div", `bench-bar ${kind}`);
    bar.style.width = `${Math.max(2, (100 * ms) / slowest)}%`;
    return el("div", "bench-row", el("span", null, label), el("div", null, bar), el("output", null, `${fixed(ms, 4)} ms`));
  });
  panel.replaceChildren(...rows, el("p", null, `Mean of ${runs} runs for ${username}. Expect the figures to move between runs.`));
}

function clearView() {
  state.token++; // a running replay or search sees this and stops
  stopReplay();
  setBusy(false);
  Object.assign(state, { ring: null, name: "" });
  clearMarks();
  resetPipeline();
  $("called").textContent = "none";
  return loadWindow(0);
}

/** Slide the window by whole windows, staying inside the filter. */
const pan = (windows) => loadWindow(Math.max(0, Math.min(state.offset + windows * WINDOW_LIMIT, state.m - WINDOW_LIMIT)));

// The called bits lie millions apart, so each press jumps to the following one.
function nextCalledBit() {
  if (state.positions.length) focusOn((state.focusIdx + 1) % state.positions.length);
  else toast("Check a username first to get its positions");
}

// data-do on a button names its action.
const ACTIONS = {
  add: addName,
  stored: () => sampleName("existing"),
  unused: () => sampleName("absent"),
  hunt: huntFalsePositive,
  clear: clearView,
  time: timeBothPaths,
  lower: () => pan(-1),
  higher: () => pan(1),
  hop: nextCalledBit,
};

// ---------- boot ----------

/** Follow /api/init-status until the filter is built; a build error is thrown. */
async function waitUntilReady() {
  const note = $("startup-note");
  let status = {};
  while (!status.ready) {
    try {
      status = await request("/api/init-status");
    } catch (error) {
      note.textContent = `No answer from the server yet (${error.message})`;
      await sleep(1000);
      continue;
    }
    const { phase, message, progress_current: done, progress_total: total } = status;
    $("startup-bar").value = total > 0 ? done / total : 0;
    if (phase === "error") {
      $("startup").classList.add("broken");
      note.textContent = `Start-up failed: ${message}`;
      throw new Error(message);
    }
    note.textContent = message || "Starting up…";
    if (!status.ready) await sleep(800);
  }
  $("startup-bar").value = 1;
  note.textContent = "Filter built";
  await sleep(600);
  $("startup").hidden = true;
}

// Sticky offsets follow the dock's real height, which changes as its buttons wrap.
function measureDock() {
  const dock = $("dock");
  const stuck = getComputedStyle(dock).position === "sticky";
  document.documentElement.style.setProperty("--dock-h", `${stuck ? dock.offsetHeight : 0}px`);
}

lookup.addEventListener("submit", (event) => {
  event.preventDefault();
  const name = typedName();
  if (name) runSearch(name);
});
document.addEventListener("click", (event) => {
  const action = event.target.closest("[data-do]")?.dataset.do;
  if (action) ACTIONS[action]();
});
new ResizeObserver(measureDock).observe($("dock"));
let pendingRedraw = 0;
window.addEventListener("resize", () => {
  cancelAnimationFrame(pendingRedraw);
  pendingRedraw = requestAnimationFrame(() => {
    measureDock(); // the dock can change between sticky and static at the same size
    drawMap(); // the route lines are drawn in pixels
  });
});
wireReplay();
resetPipeline();
waitUntilReady()
  .then(refreshStats)
  .then(() => loadWindow(0))
  .then(drawMap) // the idle route map needs k from the stats
  .catch((error) => toast(error.message, "error"));
