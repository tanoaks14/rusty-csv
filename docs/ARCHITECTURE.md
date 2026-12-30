# rusty-csv Architecture Plan — AI-First "Excel Killer"

> **Companion doc:** [`EXCEL_FEATURES.md`](./EXCEL_FEATURES.md) — the full
> Excel capability inventory this project aims to beat.
>
> **Process:** built slice-by-slice under the rust-forge playbook
> (checkpoint → types/tests → edit → gate → commit → review). Never stack a
> slice on a red gate.

---

## 1. Vision & non-goals

**Vision.** A local-first, privacy-respecting spreadsheet that:
- Handles **10M–100M+ rows** smoothly (Excel caps at ~1M rows/sheet).
- Is **AI-first**: natural-language queries, formula assistance, auto-cleaning —
  with a pluggable model provider (local default, remote opt-in).
- Is **scriptable**: headless CLI ops (import/query/export) as a first-class
  advantage over Excel.
- Matches Excel's capability set on a measured roadmap, exceeding it on speed
  and interaction.

**Non-goals (initially).** VBA compatibility, cloud co-authoring, Office add-in
ecosystem, 3D maps. These are P6-or-later and explicitly out of the critical path.

## 2. Guiding principles (rust-forge)

- Strict gates every slice: `fmt`, `clippy` (pedantic), size/anti-cheat audit,
  arch-diff layer guard, tests, doctests.
- **Domain purity:** `domain/` holds pure logic — no I/O, no framework types,
  no `std::fs`/`std::net`. Enforced by `arch-diff.py --check-layers`.
- Small modules (≤180 lines target), small structs (≤8 fields), ≤5 args.
- TDD invariant-first: failing tests before implementation.
- Perf work is **benchmark-gated** (criterion), never premature.
- No undocumented `#[allow(...)]` / `#[ignore]`. Supply chain via `deny.toml`
  + `inspect-crate.sh` before adding any dep.

## 3. Current state

Scaffolded `bin` crate at `/home/akshay/Projects/rusty csv` (crate `rusty-csv`,
lib `rusty_csv`), edition 2024, strict lints, git tag `ckpt/base`. Baseline gate
**green**. Placeholder `greet` logic only. This plan replaces the placeholder
with the real engine.

## 4. Target module layout

Single crate now; split into a Cargo workspace (`crates/core`, `crates/tui`,
`crates/web`) when the web GUI lands (P6). Layer rules enforced by arch-diff:

```text
src/
  main.rs          — thin CLI/TUI entry (init, wire deps, run)
  lib.rs           — public exports + module declarations
  config.rs        — typed, validated config (fail fast)
  error.rs         — AppError enum; focused variants per module
  domain/          — PURE: cell types, formula AST, recalc DAG semantics,
                     query semantics, undo op-log model, selection model
  storage/         — columnar file format (RCF): writer, reader, mmap,
                     chunks, zone maps, WAL, compaction, CSV import/export
  compute/         — vectorized kernels (sum/mean/min/max/filter/string/date)
                     + simd/ submodule (scoped unsafe, bench-gated)
  formula/         — lexer, parser, function registry, evaluator
                     (uses domain + compute)
  ai/              — provider trait, NL→ops, suggestions; boundary to LLM
  ui/              — TUI grid, editor, command palette (P3+)
  adapters/        — fs I/O edges, CLI arg parsing
tests/
  integration.rs   — public API & end-to-end behaviour
```

**Dependency direction (strict):**
`domain` ← everything. `compute`/`storage`/`formula`/`ai` depend on `domain`.
`ui`/`adapters`/`main` depend on the rest. **Nothing** in `domain/` imports
`storage`, `std::fs`, `std::net`, or async runtime types.

## 5. Storage engine — "RCF" (Rusty Columnar Format)

**Design goals:** 10M+ rows, sub-second column scans, append-friendly edits,
crash-safe, memory-efficient on huge files.

**Why columnar:** analytics touch few columns; contiguous per-column arrays are
cache-line friendly and SIMD-friendly; loading 2 of 20 columns reads 10% of the
file. This is the core of "fast for multiple rows and way more data".

### Format v1 layout

```text
[ Header ]      magic "RCF1", version, schema (col names + types), flags
[ Zone maps ]   per-column, per-chunk: min / max / null-count  → skip chunks
[ Chunks ]      per-column contiguous arrays, default 64K values per chunk
                typed: f64 | i64 | bool | date(i32 days) | Utf8
                Utf8: dictionary-encoded when low-cardinality, else offsets+data
[ Index ]       column → chunk offsets; row-id → (chunk, slot)
[ WAL tail ]    append-only log of cell edits + schema changes (crash safety)
```

- **mmap** for read-heavy access; buffered writes for durability.
- **Checkpoint/compaction:** WAL periodically folded into chunks; old chunks
  garbage-collected.
- **Undo/redo:** operation log (domain model), *not* file rewrites.
- **Compression:** v1 ships uncompressed numerics (simplicity + speed);
  Frame-of-Reference / zstd added later, license-checked via `inspect-crate.sh`.

### Benchmark targets (criterion, gated in P1)

| Operation | Target |
|---|---|
| 10M rows × 20 numeric cols — full column SUM | < 50 ms |
| Filter (1 predicate) + aggregate | < 100 ms |
| 1M-row CSV import | < 2 s |
| Random cell read (mmap + index) | < 1 µs |
| 100K-cell edit + recalc | < 200 ms |

## 6. Compute & SIMD strategy

**Toolchain finding (2026-12-30):** rustc 1.100.1 **stable**; `std::simd`
(portable_simd) is **nightly-only** (`E0554`), and only the stable toolchain is
installed. The scaffold also sets `unsafe_code = "forbid"`.

**Phased SIMD plan (bench-gated, never premature):**

- **Phase A — safe (default):** contiguous typed slices + iterators; rely on
  LLVM auto-vectorization for sum/min/max/count/mean. Measure with criterion.
  Most columnar scans hit good throughput here with zero `unsafe`.
- **Phase B — scoped unsafe (only if bench shows ≥1.5× win):** hand-tuned
  `std::arch` AVX2/SSE2 intrinsics in `compute::simd`, runtime
  `is_x86_feature_detected!` dispatch, scalar fallback. Lint policy change:
  crate `unsafe_code` `forbid` → `deny`, plus per-function
  `// ALLOW: SIMD kernel requires std::arch intrinsics` and a `// SAFETY:`
  block. Kept in one isolated submodule so the rest of the crate stays safe.
- **Phase C — optional:** portable_simd once stable (or a nightly-only `simd`
  feature flag) to replace hand-intrinsics with safe portable code.

**Candidate kernels:** f64 sum/mean/min/max, i64 sum, bool-mask filter,
f32 dot-product, UTF-8 prefix compare, date-diff.

## 7. Formula engine

- **Pipeline:** lexer → parser → AST (pure, in `domain`/`formula`) → evaluator
  (uses `compute` kernels).
- **Function registry:** `name → { signature, kernel fn, doc }`. Parity tracked
  as **coverage %** in `docs/FUNCTION_PARITY.md`, implemented in waves:
  - **Wave 1 (top ~30):** SUM, AVERAGE, COUNT, MIN, MAX, IF, IFERROR, AND/OR/NOT,
    ROUND, ABS, MOD, CONCAT, TEXTJOIN, LEN, TRIM, LEFT/RIGHT/MID, SUBSTITUTE,
    TEXT, TODAY, NOW, DATE, VLOOKUP, XLOOKUP, INDEX, MATCH, COUNTIF(S), SUMIF(S),
    FILTER, SORT, UNIQUE.
  - **Wave 2:** remaining stats, date, text; dynamic arrays (spill, `#`, `@`).
  - **Wave 3:** financial, engineering, database, legacy.
- **Recalc:** dependency DAG (cell → precedents), versioned cells, incremental
  topological recalc on edit; auto/manual/iterative modes; volatile-function
  policy.
- **Errors as values:** `#DIV/0!`, `#N/A`, `#REF!`, … are typed values that
  propagate — **never panics** (aligns with `panic = deny` lint).

## 8. AI-first layer

- **`ai::Provider` trait:** `complete(prompt, context) -> String` (async, with
  timeout). Implementations:
  - `LocalProvider` — HTTP to a local model server (Ollama / llama.cpp /
    OpenAI-compatible endpoint). **Default, privacy-first.**
  - `ApiProvider` — remote provider with user-supplied key (opt-in).
  - `NoopProvider` — deterministic fallback; AI features degrade gracefully.
- **Capabilities (P5):**
  - NL → formula / query / filter spec (with explanation + proposed diff).
  - Column type inference & auto-formatting suggestions.
  - Data cleaning: dedup, trim, case-fix, outlier detection — **proposed diffs,
    never auto-applied**.
  - Formula explanation & error debugging.
  - "Ask your sheet": chat over current selection/sheet with summaries.
  - Auto-sum suggestions, series prediction, anomaly highlighting.
- **Guardrails:** AI output is a suggestion the user confirms; every
  AI-proposed change is audited; data never leaves the machine unless the user
  explicitly configures a remote provider.

## 9. UI plan

- **P3 — TUI spreadsheet** (ratatui or custom): **virtualized grid** (render
  only visible rows — essential for 10M+ rows), keyboard-first (vim-like +
  Excel-like shortcuts), formula bar, command palette, status bar, dark mode.
- **P6 — optional web GUI** via the `fullstack`/`wasm` archetype; engine stays
  native, web client talks to a server (or uses a wasm core for small files).
- **TUI first** because it's the fastest path to a usable "Excel killer", is
  huge-data friendly (virtual scrolling), and is scriptable.

## 10. Phased roadmap

| Phase | Scope | Key slices |
|---|---|---|
| **P0** ✅ | Docs & plan | `EXCEL_FEATURES.md`, `ARCHITECTURE.md` (this turn) |
| **P1** | Storage engine | RCF chunk writer → mmap reader → zone maps → WAL/compaction → CSV import → criterion benches |
| **P2** | Formula engine | AST/parser/evaluator → recalc DAG → Wave 1 functions → `FUNCTION_PARITY.md` |
| **P3** | TUI grid | Virtualized grid → editing → undo/redo → navigation → command palette |
| **P4** | Data mgmt & formatting | Number formats → conditional formatting → tables → sort/filter/validation → dedup/text-to-columns → LAMBDA/LET |
| **P5** | AI layer | Provider trait → NL→query → formula assist → cleaning suggestions → ask-your-sheet |
| **P6** | Analytics & beyond | PivotTables → charts (TUI sparklines first) → Power-Query-like ETL → what-if → collab/web GUI |

## 11. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Scope explosion (Excel = 40 years of features) | Parity doc + phases; ship TUI early; measure coverage, not completion |
| SIMD / `unsafe` complexity | Phase A safe first; Phase B bench-gated, isolated submodule, scoped `// ALLOW`/`// SAFETY` |
| 480+ functions | Registry + waves + coverage metric; Wave 1 covers ~80% of real usage |
| Huge-file memory blowup | mmap + lazy chunk loading + virtualized UI rendering |
| LLM dependency / privacy | Pluggable provider; local default; deterministic fallback; audit trail |
| Supply chain / licenses | `deny.toml` + `inspect-crate.sh` before every dep |

## 12. Process (rust-forge cycle per slice)

```text
checkpoint tag <slice> → verify crate APIs → types + failing tests →
minimal edit → gate.sh --since <tag> → fix/drop (≤3) → save → review-packet
```

Never stack on a red gate. No undocumented `#[allow]`/`#[ignore]`. Fresh-eye
review (`review-packet.sh --since ckpt/base` + `security-scan.sh` +
`gate.sh --strict`) before each phase boundary.