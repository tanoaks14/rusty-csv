# rusty-csv

A fast, safe-Rust columnar spreadsheet engine, formula evaluator, interactive terminal UI, CLI, and stdio MCP server for CSV, RCF (columnar format with zone maps & dictionary encoding), and `.xlsx` (stored & DEFLATE) files.

- **Safe Rust (`unsafe_code = "forbid"`)** with strict Clippy pedantic lints (`unwrap_used`/`expect_used`/`panic` denied)
- **Minimal dependencies** (`ratatui`, `crossterm`, and pure-Rust `miniz_oxide` only in prod; zero-dep formula engine, RCF storage, XML/ZIP `.xlsx` reader/writer, SVG charts, and MCP server)
- **175 Excel-compatible worksheet functions** (Wave 1: 36/36 = 100%, plus `LET`/`INDIRECT`/`OFFSET`, Wave 2 & Wave 3 math, trig, stats, text incl. `TEXTSPLIT`, date/time, financial incl. `IRR`/`XIRR`/`RATE`/`NPER`, dotted aliases like `STDEV.P`/`MODE.SNGL`/`RANK.EQ`, `Sheet2!A1`, `$A$1`, dynamic arrays) — see [docs/FUNCTION_PARITY.md](docs/FUNCTION_PARITY.md)
- **Built-in NumPy I/O (`.npy`/`.npz`), classical ML (`ols`, `ridge`, `logistic`, `kmeans`), and optional `--features gpu` Vulkan/WGSL compute** (up to **18.7× faster** `2048×2048` GEMM on RTX 4060 Ti incl. PCIe copy)

## Benchmarks

### 10M-row Criterion kernels (`cargo bench`)

| Kernel | Midpoint | Notes |
|---|---:|---|
| `sum_i64` / `min_i64` | **1.90 ms** / **1.58 ms** | in-memory `compute::agg` |
| `sum_f64` | **3.61 ms** | in-memory `compute::agg` |
| `query/10M selective` | **47.9 µs** | stored zone maps + bulk `as_chunks::<8>()` |
| `sum_where_rcf/10M selective` | **29.8 µs** | stored zone maps + bulk decode |
| `count_where_rcf/10M selective` | **25.8 µs** | stored zone maps + bulk decode |
| `sum_where_rcf/10M all-chunks` | **5.31 ms** | faster than in-memory `sum_where` (8.16 ms) |

### 1M-row end-to-end CLI (`sales_1m`, 5 cols)

| Operation | CSV (29 MB) | RCF v2 (31 MB) |
|---|---:|---:|
| `stats` | — | **0.06 s** |
| `eval "=SUM(D1:D1000000)"` | — | **0.07 s** |
| `eval '=SUMIF(B1:B1000000,"South",D1:D1000000)'` | — | **0.06 s** |
| `pivot region,category qty --agg sum,avg,min,max,count` | 0.35 s (1-key) | **0.08 s** |
| `chart region qty --agg avg` | — | **0.06 s** |
| `spark qty` (64-char downsampled) | — | **0.07 s** |
| `profile` (distinct/dups/IQR outliers) | — | **0.12 s** |
| `filter qty >= 45` (120k matches) | — | **0.14 s** |

*(RCF v1 was 42 MB; RCF v2 dictionary-encodes low-cardinality `Text` columns to 31 MB while keeping v1 readable.)*

## Install

Requires Rust **1.88+** (edition 2024).

```bash
git clone https://github.com/tanoaks14/rusty-csv.git
cd rusty-csv
cargo install --path .
```

## Quick Start

### Interactive TUI

```bash
rusty-csv tui examples/demo.csv
```

Key highlights:
- **Mouse + keyboard:** click cells, double-click to edit, click headers to sort, scroll wheel, bracketed paste
- **Excel muscle memory:** `Enter`/`F2`/`e`/`i` edit, `=` formula with `Tab` autocomplete, `Shift+Arrows` range select with live `SEL n/sum/avg`, `Ctrl+C`/`Ctrl+V` relative formula paste (+ `wl-copy`/`xclip`/`pbcopy` OS clipboard sync)
- **Fast exploration:** `p` instant multi-agg Pivot tab (`Alt+1..9` switches tabs), `Space` toggle quick-filter on active cell value, `f` fill-down to bottom row, `Ctrl+P` / `:` command mode with live `Tab` autocomplete for commands & column names
- **AI & auditing:** `:clean` interactive `y`/`n`/`a`/`q` diff review, `:diagnose`, `:explain`, `:ask <question>`, `:quality`, `:cf`, `:fmt`, `:freeze`, `:goalseek`, `:recipe`

### CLI

```bash
rusty-csv view examples/demo.csv --rows 10
rusty-csv stats examples/demo.csv
rusty-csv eval examples/demo.csv "=SUM(D1:D10)"
rusty-csv eval examples/demo.csv '=SUMIF(C1:C10,"North",D1:D10)'
rusty-csv pivot examples/demo.csv region,in_stock qty --agg sum,avg,min,max,count,median
rusty-csv chart examples/demo.csv region qty --agg sum --top 10
rusty-csv chart examples/demo.csv region qty --svg > chart.svg
rusty-csv spark examples/demo.csv qty
rusty-csv export examples/demo.csv html --chart region qty > report.html
rusty-csv convert examples/demo.csv demo.rcf
rusty-csv diff old.csv new.csv
rusty-csv profile examples/demo.csv
rusty-csv goalseek model.csv A1 B1 100
```

### MCP Server (Agent-Driven)

Starts a zero-dependency stdio JSON-RPC 2.0 MCP server exposing 13 spreadsheet tools (`sheet_info`, `read_range`, `set_cell`, `eval_formula`, `fill_down`, `sort_sheet`, `filter_rows`, `pivot_table`, `data_quality`, `ai_clean_suggestions`, `diagnose_cell`, `goal_seek`, `export_sheet`):

```bash
rusty-csv mcp examples/demo.csv
```

Example MCP client config:

```json
{
  "mcpServers": {
    "rusty-csv": {
      "command": "rusty-csv",
      "args": ["mcp", "/path/to/data.csv"]
    }
  }
}
```

## Current Limitations

- **`.xlsx` styling & charts:** opens stored (method 0) and DEFLATE (method 8) `.xlsx` workbooks with shared strings, inline strings, numbers, booleans, formulas, and multi-sheet tabs (via Central Directory lookup), but does not preserve Excel cell styles, pivot caches, or embedded `.xlsx` charts.
- **Function coverage:** 175 of ~480 Excel functions (`LAMBDA`/structured table refs not yet implemented).
- **No `mmap` / explicit SIMD intrinsics yet:** deliberately kept under `unsafe_code = "forbid"`; LLVM auto-vectorization + stored zone maps + bulk `as_chunks::<8>()` decoding already hit sub-50 µs selective queries on 10M rows.

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench
```

## License

Dual-licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
