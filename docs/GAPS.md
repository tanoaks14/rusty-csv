# rusty-csv — Gap Analysis

> **Historical snapshot:** this file records the gap audit at commit `d1b76f6`. As of **`v1.0.0`**, all listed gaps (license, strict gate, 485/485 Excel functions, incremental recalc DAG, WAL, formula pushdown, P4/P5/P6, TUI row/col editing, 31-tool MCP, RCF v3, `.xlsx` reader & DrawingML charts, SQL engine, `auto_eda`, `value_counts`, `rolling_stats`, MAD anomaly, Holt forecast, PCA, GPU K-Means/GEMM) are implemented on `master`.

**Snapshot:** commit `d1b76f6` (2026-12-30) on `master`.
**State at snapshot:** 41 `.rs` modules, 254 tests green (242 unit + 9 integration + 3 doc),
default `gate.sh` **PASS** (`fmt/clippy/size/perf/arch/tests/docs` all ok), `cargo audit`
advisories 0.
**Caveat:** the TUI is under active development (commits landing during this analysis);
line counts and feature notes for `src/tui/*` are as of the snapshot and may shift.

This document catalogs every known gap between the current build and the target described in
`docs/ARCHITECTURE.md` and `docs/EXCEL_FEATURES.md`, so each can be scheduled as a slice.
Regenerate the live numbers with the commands in section 8.

---

## 0. Status summary

| Area | Status | Blocking a clean `--strict` gate? |
|------|--------|-----------------------------------|
| License / `cargo deny` | **FAIL** (unlicensed root crate) | Yes (license check) |
| Default gate | PASS | No |
| Strict gate (`--strict`) | **FAIL** (size + perf-audit) | Yes |
| MED security finding | open (warning) | No |
| Formula engine — Wave 1 | ~79% complete (7 funcs missing) | No |
| Formula recalc DAG | not implemented | No |
| `FUNCTION_PARITY.md` | missing (P2 deliverable) | No |
| Storage WAL / atomic rename | deferred | No |
| mmap reader | blocked (unsafe policy) | No |
| SIMD Phase B | not started | No |
| Formula pushdown to kernels | not started | No |
| Roadmap P4 / P5 / P6 | not started | No |
| Housekeeping (notes, branches) | stale | No |

---

## 1. Quality-gate gaps

### 1.1 License — blocks `cargo deny` / `security-scan` (hard error)

`Cargo.toml` has **no `license` field** (also no `description` / `repository`). `cargo deny`
reports:

```
warning[no-license-field]: license expression was not specified in manifest for crate 'rusty-csv = 0.1.0'
error[unlicensed]: rusty-csv = 0.1.0 is unlicensed
```

Result line: `advisories ok, bans ok, licenses FAILED, sources ok`.

**Fix:** add to `Cargo.toml`, e.g. `license = "MIT OR Apache-2.0"`, plus `description` and
`repository`. Confirm the chosen SPDX ids appear in `deny.toml`'s allow list (they already do).
This is a one-line unblock for the license check.

### 1.2 Strict gate (`gate.sh --strict`) — phase-boundary blocker

The default gate passes, but `--strict` escalates several size-audit and perf-audit categories
from warning to error. The strict failure set at snapshot:

**size-audit (strict errors):**

| Location | Issue | Threshold |
|----------|-------|-----------|
| `src/tui/state.rs` | 551 prod lines | > 300 (`FILE_ERR`) |
| `src/tui/render.rs` | 347 prod lines | > 300 (`FILE_ERR`) |
| `src/tui/state.rs:22` | `struct TuiApp` has 9 fields | > 8 (`FIELD_LIMIT`) |

**perf-audit (strict errors):**

| Location | Issue |
|----------|-------|
| `src/formula/lexer.rs:129` | `parse::<f64>()` accepts NaN/inf — add `.is_finite()` or `// ALLOW:` |
| `src/storage/csv.rs:63` | `parse::<f64>()` accepts NaN/inf |
| `src/storage/csv.rs:128` | `parse::<f64>()` accepts NaN/inf |
| `src/storage/codec.rs:89` | const-generic fn allocates heap buffer — use stack `[0u8; N]` |
| `src/storage/reader.rs:19` | `std::fs::read()` loads entire file into RAM |

**Strict escalation rules (from `size-audit.sh`):** `FILE_WARN=200`, `FILE_ERR=300`,
`FN_WARN=45`, `FN_ERR=70`, `FIELD_LIMIT=8`, `NEST_WARN=5`, `CLONE_WARN=8`. Under `--strict`:
files `>300`, functions `>70` lines, structs `>8` fields, undocumented `#[allow(...)]` /
`#[ignore]`, and `unsafe` without `// SAFETY:` become **errors**; files `>200` (and `<=300`),
functions `>45` (and `<=70`), and clone/nesting counts stay **warnings**. No function currently
exceeds 70 lines, so function length is not a strict blocker yet.

**Remediation plan:** split `tui/state.rs` (extract action handling / viewport logic — `types.rs`
extraction is already in flight) and `tui/render.rs` (split drawing into sub-modules); reduce
`TuiApp` fields (group into a sub-struct); address the 5 perf-audit errors (finite-check the two
`parse::<f64>()` sites, replace the codec heap buffer with a stack array, and stream/size-check
`reader.rs`).

### 1.3 MED security finding (warning)

`src/storage/reader.rs:19` — "unbounded full-file RAM load — validate size or stream via
BufReader". Same line as the perf-audit error above. Mitigate by checking
`metadata().len()` against a cap, or streaming via `BufReader`. Tracked as MED, not an error.

### 1.4 Default-gate warnings (14 at snapshot)

Not blocking, but candidates for cleanup. Files over the 200-line warn threshold:

| File | Prod lines |
|------|-----------|
| `src/tui/state.rs` | 551 (also > 300) |
| `src/tui/render.rs` | 347 (also > 300) |
| `src/ops.rs` | 297 |
| `src/domain/sheet.rs` | 287 |
| `src/cli.rs` | 269 |
| `src/formula/builtins.rs` | 243 |
| `src/formula/evaluator.rs` | 226 |
| `src/shell.rs` | 218 |
| `src/storage/query.rs` | 214 |
| `src/storage/csv.rs` | 207 |

Plus function-length warns (`tui/mod.rs:128 map_key` 48L, `tui/render.rs:56
draw_formula_bar` 47L, `tui/state.rs:114 apply_normal` 49L) and the `TuiApp` 9-field warn.

---

## 2. Formula-engine gaps

### 2.1 Wave-1 function coverage (~79%)

Wave 1 is defined in `ARCHITECTURE.md` §7 (top ~30 functions). Status at snapshot:

| Function | Status | | Function | Status |
|----------|--------|-|----------|--------|
| SUM | done | | DATE | done |
| AVERAGE | done | | VLOOKUP | done |
| COUNT | done | | XLOOKUP | done |
| MIN | done | | INDEX | done |
| MAX | done | | MATCH | done |
| IF | done | | COUNTIF | done |
| IFERROR | done | | SUMIF | done |
| AND | done | | **TEXTJOIN** | **missing** |
| OR | done | | **TEXT** | **missing** |
| NOT | done | | **TODAY** | **missing** |
| ROUND | done | | **NOW** | **missing** |
| ABS | done | | **FILTER** | **missing** |
| MOD | done | | **SORT** | **missing** |
| CONCAT | done | | **UNIQUE** | **missing** |
| LEN | done | | COUNTIFS / SUMIFS (multi-criteria) | missing |
| TRIM | done | | | |
| LEFT / RIGHT / MID | done | | | |
| SUBSTITUTE | done | | | |

**Implemented beyond Wave 1:** COUNTA, MEDIAN, INT, FLOOR, SQRT, YEAR, MONTH, DAY, AVERAGEIF.

**Notes on the missing 7:**
- `TODAY` / `NOW` need a **clock-injection seam** so the pure evaluator stays free of
  `std::time` (a `Clock` trait/parameter threaded into evaluation). This was the deferred half of
  the original "date functions" plan; `DATE`/`YEAR`/`MONTH`/`DAY` shipped without it.
- `TEXTJOIN` needs the text machinery plus a delimiter and an ignore-empty flag.
- `TEXT` needs Excel-style number/date formatting (currently Number→text uses Rust's default
  `Display`; date→text is unimplemented — see 2.5).
- `FILTER` / `SORT` / `UNIQUE` are **dynamic-array** functions (spill ranges), which interact with
  the recalc engine and the `#`/`@` operator model (Wave 2, section 2.4).

### 2.2 `FUNCTION_PARITY.md` missing (P2 deliverable)

`ARCHITECTURE.md` §7 and the P2 roadmap row call for parity to be tracked as a **coverage %** in
`docs/FUNCTION_PARITY.md`. That file does not exist. It should enumerate the full 480+ function
set with implemented/missing status per wave, so coverage is measurable rather than inferred from
grep. (This document's section 2.1 is a partial, Wave-1-only view.)

### 2.3 Recalculation engine — not implemented

`ARCHITECTURE.md` §7 specifies a **dependency DAG** (cell → precedents), versioned cells, and
incremental topological recalc on edit, with auto/manual/iterative modes and a volatile-function
policy. None of this exists yet:

- `src/domain/sheet.rs` is "pure domain data — no I/O and no dependency on the formula evaluator".
- `src/formula/sheet_eval.rs` provides a cycle-safe, memoized `SheetResolver` (circular refs →
  `#REF!`), but there is no precedent graph, no cell versioning, and no incremental recalc.
- Editing a cell currently re-evaluates on demand; there is no DAG-driven propagation.

This is a substantial P2/P4 item and a prerequisite for dynamic arrays (2.4) and for correct,
fast recalculation on 100k+ cell edits (ARCHITECTURE benchmark target: "100K-cell edit + recalc
< 200 ms").

### 2.4 Dynamic arrays (Wave 2)

Spill ranges, the `#` (spill) and `@` (implicit intersection) operators, and array-typed values
are not implemented. Required for `FILTER`/`SORT`/`UNIQUE` and modern Excel semantics.

### 2.5 Date / text formatting gaps

- No date literal syntax in formulas (dates only arrive via cells/`DATE()`).
- `DATE()` exists, but `TODAY()`/`NOW()` do not (clock seam, 2.1).
- Date→text rendering is unimplemented: text functions reject `Value::Date` with `#VALUE!`
  (`formula/function.rs` `to_text`). Number→text uses Rust default `Display`, not Excel number
  formatting. Full formatting belongs to P4 (number formats).

---

## 3. Storage & compute gaps

### 3.1 WAL and atomic rename — deferred

`src/storage/writer.rs:15`: "v1 is a plain create+write; WAL and atomic rename arrive in a later
slice." The P1 roadmap row ("RCF chunk writer → mmap reader → zone maps → WAL/compaction → CSV
import → criterion benches") is therefore only partially complete: chunk writer, zone maps, CSV
import, and benches are done; **WAL, compaction, and atomic rename are not**. Without WAL/atomic
rename, an interrupted write can corrupt a file.

### 3.2 mmap reader — blocked

The mmap read path (target: random cell read < 1 µs) is blocked pending an explicit
`unsafe_code = "forbid"` policy decision (`ARCHITECTURE.md` §6 reserves relaxation for bench-gated
SIMD only; `memmap2::Mmap::map` is `unsafe`). Needs a policy call before work can start.

### 3.3 SIMD Phase B — not started

`ARCHITECTURE.md` §6 phased plan: Phase A (safe Rust + LLVM auto-vectorization, measured) is done
and benchmarked. **Phase B** (hand-tuned `std::arch` AVX2/SSE2 in an isolated `compute::simd`,
gated on a measured ≥1.5× win, `forbid`→`deny` + `// SAFETY`) has not been started. **Phase C**
(`portable_simd` when stable) is future. Note: `std::simd` is nightly-only on the current stable
toolchain (verified `E0554`), so Phase C is blocked on toolchain.

### 3.4 Formula pushdown to fast kernels — not started ("option C")

Aggregates over whole-column ranges currently evaluate through the **f64 scalar path** (the
evaluator flattens a range to `Vec<Value>` and aggregates). The fast kernels
(`compute::agg::sum_i64`, `storage::query::sum_where_rcf` / `count_where_rcf`) exist and are
benchmarked, but formulas do not route through them. Routing whole-column `SUM`/`COUNT`/`MIN`/
`MAX` over RCF/stored tables to these kernels is the main remaining **10M-row performance story**
for the formula engine. (P1 slice 10 measured `sum_where_rcf` at ~343 µs selective vs ~5.5 ms
in-memory scalar — a ~16× gap to capture.)

### 3.5 Kernel-level perf follow-ups

- Bulk-decode `i64` chunks instead of per-value `codec::read_i64` (closes the "all-chunks"
  `sum_where_rcf` gap: 51.8 ms stored vs 8.3 ms in-memory at 10M rows).
- Float variants of the `*_where` kernels (current fused kernels are i64-only).
- A table-size clamp so huge ranges do not iterate O(range) during flatten.
- Rectangular ranges (`A1:B10`) in the evaluator (currently same-column only; cross-column →
  `#REF!`).

---

## 4. Roadmap phase status

From `ARCHITECTURE.md` §10:

| Phase | Scope | Status at snapshot |
|-------|-------|--------------------|
| **P0** | Docs & plan | Done (`EXCEL_FEATURES.md`, `ARCHITECTURE.md`) |
| **P1** | Storage engine | Mostly done: RCF chunk writer, zone maps, CSV import, criterion benches. **Missing:** mmap reader (blocked), WAL/compaction/atomic rename (deferred) |
| **P2** | Formula engine | Core done: lexer/parser/evaluator, errors-as-values, cell refs, ranges, calls, resolvers, Wave-1 aggregates + text + logic + date + conditional + lookup. **Missing:** recalc DAG (2.3), `FUNCTION_PARITY.md` (2.2), 7 Wave-1 funcs (2.1), dynamic arrays (2.4) |
| **P3** | TUI grid | Largely done: virtualized grid, dark mode, editing (incl. `=formulas`), undo/redo, navigation, search, sort, mouse, paste, key repeat, input cursor, Excel shortcuts, formula bar, help/stats modals, CLI (`view/stats/eval/filter/sort/convert/shell/tui`) + REPL. **Remaining:** command palette is minimal; size/strict cleanup (1.2); polish |
| **P4** | Data mgmt & formatting | **Not started:** number formats, conditional formatting, tables, sort/filter/validation UX, dedup/text-to-columns, LAMBDA/LET |
| **P5** | AI layer | **Not started:** `ai::Provider` trait (Local/Api/Noop), NL→query, formula assist, cleaning suggestions, ask-your-sheet |
| **P6** | Analytics & beyond | **Not started:** PivotTables, charts (TUI sparklines first), Power-Query-like ETL, what-if, collab/web GUI |

---

## 5. UI (TUI) gaps

Beyond the strict-gate size issues (1.2):

- **Command palette** is minimal (a `:` command mode exists); the P3 scope envisions a fuller
  command palette.
- **No copy/paste of cell ranges to the system clipboard** (bracketed-paste input is supported,
  but clipboard integration is not wired).
- **No charts/sparklines** (P6) and **no conditional formatting rendering** (P4).
- **Column resize / freeze panes / multi-select** not present.
- Performance under very large row counts is unbenchmarked in the TUI specifically (the engine
  kernels are benchmarked; the render path is virtualized but not yet measured against the
  "10M+ rows" target).

---

## 6. Housekeeping

### 6.1 `.pi-notes.md` is stale

The "Next concrete step" section still lists options **A (date functions)** and **B (logic
functions)** as pending, but both shipped in `feat/excel-csv` (logic functions and
`DATE`/`YEAR`/`MONTH`/`DAY`). Only **C (formula pushdown)** remains from that list. The notes also
predate the TUI/lookup/conditional-aggregate merges. Update before the next slice so handoff is
accurate.

### 6.2 Merged branches and leftover tags

Merged feature branches still exist locally: `feat/tui`, `feat/tui-interactive`,
`feat/excel-lookups`, `feat/excel-csv`. Baseline tags remain: `ckpt/base`, `ckpt/base-excel-csv`,
`ckpt/base-excel-lookups`, `ckpt/base-tui`. Prune merged branches/tags once the work is confirmed
landed (keep a current baseline tag for the next `gate.sh --since`).

---

## 7. Prioritized recommendations

1. **License fix (1 line)** — unblocks `cargo deny` / `security-scan`. Do first.
2. **Strict-gate cleanup** — split `tui/state.rs` + `tui/render.rs`, group `TuiApp` fields, fix
   the 5 perf-audit errors. Gets the repo to a clean `--strict` phase-boundary state after the TUI
   merges. (Coordinate with the in-flight `types.rs` extraction so edits do not collide.)
3. **`FUNCTION_PARITY.md`** — codify function coverage so progress is measurable.
4. **Wave-1 completion** — `TEXTJOIN`, `TEXT` (needs formatting), then `TODAY`/`NOW` (clock seam);
   defer `FILTER`/`SORT`/`UNIQUE` until the recalc DAG / dynamic arrays land.
5. **Formula pushdown (option C)** — the highest-value performance work for the "huge data" goal.
6. **Recalc DAG** — prerequisite for dynamic arrays and fast edit/recalc.
7. **WAL + atomic rename** — durability for the storage engine.
8. **P4/P5/P6** — schedule as separate phases once P1–P3 are hardened.

---

## 8. Regenerating the live numbers

```bash
cd rusty-csv

# Default gate (must PASS):
~/.pi/agent/skills/rust-forge/scripts/gate.sh . --since <baseline-tag>

# Strict gate (phase boundary — currently FAILS, see section 1.2):
~/.pi/agent/skills/rust-forge/scripts/gate.sh . --strict

# Size audit (warnings/errors):
~/.pi/agent/skills/rust-forge/scripts/size-audit.sh .

# Perf audit (strict errors in section 1.2):
~/.pi/agent/skills/rust-forge/scripts/perf-audit.sh . --strict

# Security / license:
~/.pi/agent/skills/rust-forge/scripts/security-scan.sh .

# Prod line counts per file (warn > 200, strict-error > 300):
for f in $(find src -name '*.rs'); do
  awk -v f="$f" '/#\[cfg\(test\)\]/{exit} {n++} END{printf "%4d  %s\n", n, f}' "$f"
done | sort -rn

# Test count:
cargo test --quiet 2>&1 | grep "test result"
```