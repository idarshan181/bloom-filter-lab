---
name: BloomLab
description: A Bloom filter as a bingo hall laid out like a transit diagram
colors:
  night: "#08201a"
  hall: "#0e3b2e"
  hall-2: "#134a3a"
  hall-line: "#2f6352"
  hall-ink: "#eef5f0"
  hall-mute: "#a9cbbd"
  card: "#f4f6f1"
  card-2: "#e6ebe4"
  ink: "#0f2a21"
  ink-2: "#355247"
  ink-3: "#536b61"
  rule: "#cdd7cf"
  yellow: "#ffd23f"
  bit-0: "#b4bfb6"
  bit-1: "#1d7a47"
  bit-reading: "#e8a317"
  bit-zero: "#d33a24"
  bit-just-set: "#6fe3a8"
  false-positive: "#2856c5"
typography:
  display:
    fontFamily: "Bricolage Grotesque, Avenir Next, Segoe UI, sans-serif"
    fontSize: "30px"
    fontWeight: 800
    lineHeight: 1
    letterSpacing: "-0.02em"
  headline:
    fontFamily: "Bricolage Grotesque, Avenir Next, Segoe UI, sans-serif"
    fontSize: "22px"
    fontWeight: 700
    lineHeight: 1.2
    letterSpacing: "-0.01em"
  title:
    fontFamily: "Bricolage Grotesque, Avenir Next, Segoe UI, sans-serif"
    fontSize: "20px"
    fontWeight: 700
    lineHeight: 1.2
    letterSpacing: "-0.01em"
  lede:
    fontFamily: "Bricolage Grotesque, Avenir Next, Segoe UI, sans-serif"
    fontSize: "18px"
    fontWeight: 500
    lineHeight: 1.35
  body:
    fontFamily: "Bricolage Grotesque, Avenir Next, Segoe UI, sans-serif"
    fontSize: "15px"
    fontWeight: 500
    lineHeight: 1.5
  caption:
    fontFamily: "Bricolage Grotesque, Avenir Next, Segoe UI, sans-serif"
    fontSize: "14px"
    fontWeight: 500
    lineHeight: 1.5
  number:
    fontFamily: "Martian Mono, ui-monospace, Cascadia Mono, Consolas, monospace"
    fontSize: "14px"
    fontWeight: 600
    lineHeight: 1.5
rounded:
  byte: "6px"
  lane: "10px"
  badge: "14px"
  card: "18px"
  pill: "999px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "16px"
  lg: "24px"
  page: "clamp(16px, 2.5vw, 36px)"
components:
  button-primary:
    backgroundColor: "{colors.yellow}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.pill}"
    padding: "6px 20px"
    height: "44px"
  button-outline:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    rounded: "{rounded.pill}"
    padding: "6px 14px"
    height: "44px"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.hall-mute}"
    rounded: "{rounded.pill}"
    padding: "6px 11px"
    height: "44px"
  text-input:
    backgroundColor: "#ffffff"
    textColor: "{colors.ink}"
    rounded: "{rounded.pill}"
    padding: "8px 16px"
    height: "44px"
  band:
    backgroundColor: "{colors.night}"
    textColor: "{colors.hall-ink}"
  card-stock:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "{rounded.card}"
  call-ball:
    backgroundColor: "{colors.card}"
    textColor: "{colors.ink}"
    rounded: "{rounded.pill}"
    size: "30px"
  station-number:
    backgroundColor: "{colors.ink}"
    textColor: "{colors.card}"
    rounded: "{rounded.pill}"
    size: "34px"
  station-number-active:
    backgroundColor: "{colors.yellow}"
    textColor: "{colors.ink}"
  icon-button-play:
    backgroundColor: "{colors.yellow}"
    textColor: "{colors.ink}"
    rounded: "{rounded.pill}"
    size: "44px"
  badge-taken:
    backgroundColor: "#fbe6e1"
    textColor: "#b02f18"
    rounded: "{rounded.badge}"
    padding: "10px 16px"
  badge-available:
    backgroundColor: "#dff2e6"
    textColor: "#166a3b"
    rounded: "{rounded.badge}"
    padding: "10px 16px"
  badge-false-positive:
    backgroundColor: "#e5ebfb"
    textColor: "{colors.false-positive}"
    rounded: "{rounded.badge}"
    padding: "10px 16px"
---

# Design System: BloomLab

## Overview

**Creative North Star: "The Bingo Hall Route Map"**

A Bloom filter is a bingo card. A name calls k numbers; each number is a call ball standing as a stop on one long transit line that runs from bit 0 to bit m; the filter itself is the card, one dot per bit, and every checked bit gets a translucent dauber circle. The page is a deep hall-green room under a dark sticky band, with cool card-stock panels laid on it. The route map spans the full width; under it sit the caller's sheet (six stations on a vertical line) and the bit card.

Density is high but legible: every value on screen is a live number from the running filter, so the system spends its colour on state and its type contrast on numbers. Shapes are round throughout (balls, dots, pills, softly rounded cards), because bingo balls, daubs and transit stops are all circles. Decoration is never added; the bingo and transit devices exist only where they carry data.

**Key Characteristics:**
- Hall-green ground, night band, cool card stock with an 18px corner.
- Colour encodes bit state only; yellow means "your turn".
- Every number is real, set in Martian Mono, and never breaks inside itself.
- Circles everywhere: call balls, station numbers, bit dots, daubs, pills.
- Route lines and station lines are the structural device, not boxes.

## Colors

A dark green hall with pale card stock, where saturated colour appears only as bit state and the one yellow of "your turn".

### Primary
- **Caller Yellow** (yellow): the primary action pill, the play button, the active station, the current call ball's ring, the current lane, the terminus dot, the window band on the trunk, the focus outline and the selection. Never a state colour.

### Bit States (the legend)
- **Unset Grey** (bit-0): a 0 bit; the faint dot on the card.
- **Set Green** (bit-1): a 1 bit; the green ball, lane value "1", the Ask-the-database gate row, the Bloom benchmark bar.
- **Reading Amber** (bit-reading): the bit being inspected right now.
- **Zero-Found Red** (bit-zero): the 0 that ends the search; the Skip-the-database gate row; error toasts and init failure.
- **Just-Set Mint** (bit-just-set): bits flipped by an Add.
- **False-Positive Blue** (false-positive): only the FALSE POSITIVE badge.

On the dark hall the route lines use brighter siblings of these states so they read against `hall`. They are CSS tokens, read by app.js: `--lit-bi #f2b632` (reading), `--lit-b1 #4cc27f` (set), `--lit-bz #ff6b52` (zero), `--lit-idle rgba(169,203,189,0.75)`; just set uses `--bj`, unchecked uses `--hall-line`. The thesis line uses `--lit-bz` for "Any 0" and `bit-just-set` for "All 1s" for the same reason. These are dark-ground renderings of the same states, not new meanings.

### Neutral
- **Night** (night): the sticky band.
- **Hall Green** (hall): the page ground, and the 3-4px halo that separates balls and dots from lines.
- **Raised Hall** (hall-2): ghost stops, unchecked balls, band button hover, init banner.
- **Hall Line** (hall-line): the trunk, idle routes, separators on dark.
- **Hall Ink / Hall Mute** (hall-ink, hall-mute): text on dark; primary and secondary.
- **Card Stock / Card Shade** (card, card-2): panels, call balls; the replay bar and byte chips.
- **Ink / Ink 2 / Ink 3** (ink, ink-2, ink-3): text on card in three steps; the station line.
- **Card Rule** (rule): dividers on card, pending station line.

### Named Rules
**The State-Only Rule.** Grey 0, green 1, amber reading, red zero found, mint just set, blue false positive. No other element may borrow a state colour for decoration, and no state may be shown in a colour outside this list.

**The Your-Turn Rule.** Yellow marks the one thing the user acts on or is looking at now: the primary action, the current step, the current ball, the window. It never marks a bit value.

## Typography

**Display Font:** Bricolage Grotesque (with Avenir Next, Segoe UI)
**Mono Font:** Martian Mono (with ui-monospace, Cascadia Mono, Consolas)

Both are self-hosted variable woff2 files in `viz/fonts/`, latin and latin-ext subsets. No external font requests.

**Character:** Bricolage is the caller's voice, warm and a little loud; Martian Mono is the printed number on the ball and the card, wide and unambiguous.

### Hierarchy
- **Display** (800, 30px, 1): the BloomLab wordmark only, "Lab" in yellow.
- **Headline** (700, 22px, 1.2): station names on the caller's sheet.
- **Title** (700, 20px, 1.2): card titles (The filter, Live metrics).
- **Lede** (500, 18px, 1.35, max 62ch): the thesis line over the route map; verdict and explain lines use 600-700 at 17-18px.
- **Body** (500, 15px, 1.5): default text and buttons (buttons at 700).
- **Caption** (14px): legends, notes, meta rows, map caption.
- **Number** (Martian Mono 600, 14px on card, never below 14px inline, tracked at -0.06em): every digit that comes from the filter.

### Named Rules
**The Real Number Rule.** Every number is real and set in Martian Mono with `white-space: nowrap`; inline numbers in prose are wrapped by the shared `withNums` helper into a `.num` span (600, 0.82em). A number never wraps or breaks inside itself.

**The No-Kicker Rule.** No uppercase tracked labels anywhere: no kickers, eyebrows or tracked-caps section labels. The required all-caps badge wording is set without tracking.

## Layout

A sticky night band holds the wordmark and every control in one row at desktop widths; its real height is measured at runtime (`measureBand`) and written to `--band-h`, so the replay bar and bit card stick just under it. Below it, a full-width route map: a 200px terminus column on the left (the name and a yellow terminus dot) and the trunk on the right, with k route lines fanning to call balls standing on it and a 0, quarter, half, three-quarter, m scale under it. Under the map a two-column grid: the caller's sheet (fluid) and the bit card plus facts (420-680px), 24px gap.

Page padding is `clamp(16px, 2.5vw, 36px)`. Rhythm is 4/8/16/24px. The bit canvas is 160 x 100 cells of 4px, 16,000 bits per window.

Responsive: at 1360px the band subtitle sets in two 14px lines to keep one row; at 1240px the band separators hide; at 1000px the layout drops to one column and the bit card stops sticking; at 860px the band becomes static and its controls a two-column grid, the page reorders to controls, pipeline, route map, bit card (the brief's phone order), the terminus sits above the trunk, facts stack, byte chips go 8 across, the formula sum column hides, and each lane's dot strip takes its own line.

## Elevation & Depth

Hybrid: the hall is flat and tonal (night, hall, hall-2), and only card stock lifts off it. Balls get a printed inner shade and a hall-coloured halo so they sit on the line rather than float.

### Shadow Vocabulary
- **Card lift** (`box-shadow: 0 1px 0 rgba(0,0,0,0.18), 0 16px 30px -20px rgba(0,0,0,0.75)`): caller's sheet, bit card, facts, toasts.
- **Ball shade** (`box-shadow: inset -3px -4px 0 rgba(0,0,0,0.14), 0 0 0 3px var(--hall)`): call balls, with a radial highlight at 26% 22%.
- **Halo** (`0 0 0 3-4px` in the surface colour): separates stops, station numbers and the terminus from the line beneath.
- **Daub spread** (`0 0 0 4px color-mix(state 28-30%)`): the dauber circle on DOM dots and gate rows.

### Named Rules
**The Card-Stock-Only Rule.** Only card stock casts a shadow. Nothing on the hall itself is lifted.

## Shapes

Circles and pills. Balls, station numbers, bit dots, daubs, terminus, icon buttons and every button and input are full circles or 999px pills. Card stock uses an 18px corner, the stamp badge 12px, lane rows 10px, byte chips 6px. Lines are the other half of the language: 3.5px rounded route strokes on the map, a 6px trunk, a 4px vertical station line on the sheet that turns rule-grey past the current step.

## Components

### Buttons
- **Shape:** full pill (999px), 44px min height, 2px border.
- **Primary:** Caller Yellow fill, ink text, 20px side padding. One per context: Check in the band.
- **Outline:** transparent, 2px border in the text colour (hall-ink on the band, ink on card); hover fills white on card, raised hall on the band.
- **Ghost:** 1.5px dashed border, 600 weight; on the band, hall-mute turning hall-ink on hover. Used for the secondary actions (Stored name, Unused name, Hunt false positive, Clear view) and window navigation.
- **Focus:** 3px yellow outline, 2px offset, on every interactive element. Active presses down 1px.

### Inputs / Fields
- **Style:** white pill, 2px card-stock border, Martian Mono 600 14px, ink-3 placeholder.
- **Focus:** the shared 3px yellow outline.

### Navigation (the band)
Night background, 1px hall-line border beneath (a rule, not a shadow), wordmark left, controls right, a visible "Name to check" label over the input, 1px separators between control groups. During a search the controls dim to 0.55 and stay clickable.

### Cards / Containers (card stock)
- **Corner Style:** 18px.
- **Background:** card; card-2 for the sticky replay bar.
- **Shadow Strategy:** card lift.
- **Internal Padding:** 14-20px.

### Route Map (signature)
The name is a terminus; k route lines leave a yellow dot and bend down to call balls on the trunk. Each ball is a `--ball` (30px) printed ball with its position index; its fill and its route stroke both take the bit state of that call. Unchecked balls are flat raised-hall discs; ghost stops show the idle shape before any search; the current ball scales 1.18 with a 5px yellow ring; crowded balls rise 32px. The yellow window band on the trunk marks the 16,000-bit window shown on the bit card.

### Caller's Sheet (stations)
Six stations on a 4px vertical line: 34px numbered discs in Martian Mono. Done: ink disc. Active: yellow disc, the row washed in 24% yellow. Pending: outlined disc, ink-3 text, rule-grey line. Skipped: card-2 disc with an ink-3 ring. The replay bar (play, step, range, step count) sticks to the sheet's top.

### Lanes and Daubs
One zoomed strip of 25 dots per position: index, position, strip, value. The checked bit is a larger dot with a 4px daub ring in its state colour; the current lane is washed in 45% yellow; unchecked lanes sit at 40% opacity. On the canvas, unset dots are 1.05px radius and all others 1.6px; a daub is a circle about 38px across drawn at 0.55 alpha with a 0.22 alpha spread 5px wider, painted under the dots so neighbouring bits keep their colour, and the bit being read settles in from 2.2x scale with a 2px ink stroke.

### Database Gate
Two rows, Skip and Ask, each with a 14px ring. The taken branch fills: red with a red daub ring for Skip, green with a green daub ring for Ask.

### Stamp Badge
Martian Mono 700 14px, 3px dashed border in currentColor, 12px corner, stamped in with a 280ms scale and 1deg turn. Taken red, available green, false positive blue, each on its own pale tint.

### Bit Card
"Window a–b of m" over a 3px ink rule, the canvas grid, a meta line (Set, Focus) and ghost window navigation. When the column is taller than the screen it scrolls on its own, so the metrics stay reachable.

### Facts
Two columns of definition rows on 1px rules: label in ink-2, value in Martian Mono right-aligned; the benchmark bars grow from the left, ink for DB, green for Bloom.

## Do's and Don'ts

### Do:
- **Do** keep colour for bit state: grey 0, green 1, amber reading, red zero found, mint just set, blue false positive.
- **Do** use yellow only for "your turn": the primary action, the current step, the current ball and lane, the window band, focus.
- **Do** set every number in Martian Mono, real from the filter, with `white-space: nowrap`; route prose numbers through `withNums`.
- **Do** draw state as circles: balls, dots, daubs, gate rings.
- **Do** separate a stop from its line with a halo in the surface colour.
- **Do** keep motion short and eased (`cubic-bezier(0.16, 1, 0.3, 1)`, 200-320ms) and collapse it under reduced motion.

### Don't:
- **Don't** use a state colour for decoration, or yellow for a bit value.
- **Don't** show an invented, rounded-for-show or placeholder number.
- **Don't** use kickers, eyebrows or tracked-caps labels.
- **Don't** use em dashes in UI copy.
- **Don't** add boxes around content that a line or a station already organises.
- **Don't** load fonts or assets from outside `viz/`.
