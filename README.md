# rusty-csv

A fast, safe-Rust columnar spreadsheet engine, formula evaluator, interactive terminal UI, NumPy/ML/GPU toolkit, CLI, and stdio MCP server for CSV, RCF (columnar format with zone maps, dictionary encoding & byte-offset directory), `.xlsx` (stored & DEFLATE), and `.npy`/`.npz` files.

- **Safe Rust (`unsafe_code = "forbid"`)** with strict Clippy pedantic lints (`unwrap_used`/`expect_used`/`panic` denied)
- **Minimal dependencies** (`ratatui`, `crossterm`, and pure-Rust `miniz_oxide` only in default builds; optional `--features gpu` adds `wgpu` + `pollster`)
- **485 Excel-compatible worksheet functions (~100% of Excel's ~480 standard library)** (Wave 1–10 incl. full legacy compat aliases, Bessel `BESSEL{I,J,K,Y}`, complex reciprocals `IM{CSC,SEC,COT,CSCH,SECH}`, matrix algebra `MUNIT`/`MDETERM`/`MINVERSE`/`MMULT`, `RANDARRAY`/`TRIMRANGE`/`PERCENTOF`, `LINEST`/`LOGEST`/`GROWTH`/`GROUPBY`, bond pricing `PRICE`/`YIELD`/`DURATION`/`MDURATION`/`VDB`/`ACCRINT`/`AMOR{DEGRC,LINC}`/`COUP*`, DB `DVAR`/`DVARP`/`DSTDEV`/`DSTDEVP`, byte-text `LENB`..`REPLACEB`, `ENCODEURL`/`HYPERLINK`, `AREAS`/`ISREF`/`ISFORMULA`/`CELL`/`INFO`, Excel 365 `BYCOL`/`MAKEARRAY`/`SORTBY`, `LET`/`LAMBDA`/`MAP`/`REDUCE`/`SCAN`/`BYROW`, structured **`Table[Col]` / `[@Col]`** refs, `Sheet2!A1`, `$A$1` — all 485 verified in [formula_matrix.rs](tests/formula_matrix.rs)) — see [docs/FUNCTION_PARITY.md](docs/FUNCTION_PARITY.md)
- **Zero-dependency Apache Parquet v1 reader & writer (`.parquet` I/O with `GZIP`/`UNCOMPRESSED`, `PLAIN` + RLE def levels, `DATA_PAGE`/`DATA_PAGE_V2` via `convert`, `stats`, `sql`, `tui`, `parquetinfo`, `parquet_info`), lossless `.xlsx` metadata fidelity (`named_ranges`, `merged_cells`, `comments`, preserved `xl/styles.xml` via `xlsxmeta`, `evalnamed`, `:defname`, `:evalnamed`, `:note`, `:merge`, `:exportmeta`, `xlsx_inspect_meta`, `xlsx_export_rich`), multi-variable constrained Solver & 1D/2D What-If Data Tables (`solver`, `datatable`, `:solver`, `:datatable`, `solve_model`, `data_table`), out-of-core paged CSV streaming engine (`PagedCsvIndex`, `STRIDE = 1_024`, `< 50 MB` RAM for 10M–50M+ row CSVs via `page`, `:page`, `paged_read`), built-in SQL v2 engine (`DISTINCT`, arithmetic exprs, `OVER` window functions `ROW_NUMBER`/`RANK`/`LAG`/`LEAD`/`SUM`/`AVG`, multi-file `INNER`/`LEFT JOIN`, `WHERE`, `GROUP BY`, `HAVING`, `ORDER BY`, `LIMIT`), fuzzy matching & smart deduplication (`jaro_winkler`, `levenshtein_ratio`, `fuzzydedup`, `fuzzyjoin`), side-by-side snapshot/file Diff tab (`:snapshot`, `:diffsnap`, `:difffile`), Unicode Braille plots (`line`/`scatter`+OLS/`box`/`bar`), one-command `AutoML` leaderboard (`OLS`/`Ridge`/histogram `GBDT`), `auto_eda`, `value_counts`, `O(N)` `rolling_stats`, time-series forecasting (`Holt`), `MAD` anomaly detection, `PCA`, Unicode histograms, NumPy I/O (`.npy`/`.npz`), classical ML (`ols`, `ridge`, `logistic`, `kmeans`), 2D cross-tab pivots, hash joins, SVG charts, styled `.xlsx` export, and optional `--features gpu` Vulkan/WGSL compute**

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

| Operation | CSV (29 MB) | RCF v3 (31 MB) |
|---|---:|---:|
| `stats` | — | **0.06 s** |
| `eval "=SUM(D1:D1000000)"` | — | **0.07 s** |
| `eval '=SUMIF(B1:B1000000,"South",D1:D1000000)'` | — | **0.06 s** |
| `eval '=SUMIFS(D1:D1000000,B1:B1000000,"South",D1:D1000000,">=20")'` | — | **0.05 s** |
| `pivot region,category qty --agg sum,avg,min,max,count` | 0.35 s (1-key) | **0.08 s** |
| `chart region qty --agg avg` | — | **0.06 s** |
| `spark qty` (64-char downsampled) | — | **0.07 s** |
| `profile` (distinct/dups/IQR outliers) | — | **0.12 s** |
| `filter qty >= 45` (120k matches) | — | **0.14 s** |
| `np corr id,qty,price` | — | **0.05 s** |
| `ml ols qty price` | — | **0.06 s** |
| `ml kmeans qty,price 4 --device cpu` | — | **0.15 s** |
| `np export-npz ... sales_1m.npz` | — | **0.17 s** (23 MB) |

*(RCF v1 was 42 MB; RCF v2/v3 dictionary-encode low-cardinality `Text` columns to 31 MB, and v3 adds an `ncols * u64` byte-offset table so skip-scan queries seek past variable-width `Text` columns while keeping v1 and v2 readable.)*

### Optional GPU compute (`--features gpu`, RTX 4060 Ti 16 GB Vulkan)

| Workload | CPU (1-thread) | RTX 4060 Ti | Speedup |
|---|---:|---:|---:|
| `GEMM 512×512` (incl. PCIe) | 7.97 ms | **1.24 ms** | **6.44×** |
| `GEMM 1024×1024` (incl. PCIe) | 63.09 ms | **5.11 ms** | **12.35×** |
| `GEMM 2048×2048` (incl. PCIe) | 513.98 ms | **27.45 ms** | **18.73×** |
| `1M K-Means k=16` (fused WGSL argmin) | 1.25 s | **0.54 s** | **2.31×** |
| `1M K-Means k=64` (fused WGSL argmin) | 6.22 s | **2.59 s** | **2.40×** |

## Install

Requires Rust **1.88+** (edition 2024).

```bash
git clone https://github.com/tanoaks14/rusty-csv.git
cd rusty-csv
cargo install --path .
# Or with Vulkan/WGSL GPU compute support:
cargo install --path . --features gpu
```

## Quick Start

### Interactive TUI

```bash
rusty-csv tui examples/demo.csv
```

Key highlights:
- **Mouse + keyboard:** click cells, double-click to edit, click headers to sort, scroll wheel, bracketed paste
- **Excel muscle memory:** `Enter`/`F2`/`e`/`i` edit, `=` formula with `Tab` autocomplete (485 functions), `Shift+Arrows` range select with live `SEL n/sum/avg`, `Ctrl+C`/`Ctrl+V` relative formula paste (+ `wl-copy`/`wl-paste`, `xclip`, `pbcopy`/`pbpaste` OS clipboard)
- **Fast exploration:** `p` instant multi-agg Pivot tab (`Alt+1..9` switches tabs), `Space` toggle quick-filter on active cell value, `f` fill-down to bottom row, `o`/`O` insert row below/above, `D` delete row, `y` yank row, `P` / `:insertpaste [top|mid|bottom|row]` insert copied rows, `Ctrl+X` cut, `w` / `:autofit [col|all]`, `↑/↓` command/search history, `Ctrl+P` / `:` command mode with live `Tab` autocomplete (`:insertrow`, `:delrow`, `:duprow`, `:sql`, `:anomaly`, `:forecast`, `:pca`, `:hist`, `:crosstab`, `:svgchart`, `:xlsxchart`) and incremental `DepGraph` recalculation
- **AI & auditing:** `:clean` interactive `y`/`n`/`a`/`q` diff review, `:diagnose`, `:explain`, `:ask <q>`, `:ollama [model] <q>`, `:quality`, `:cf`, `:fmt`, `:freeze`, `:goalseek`, `:recipe`

### CLI

```bash
rusty-csv view examples/demo.csv --rows 10
rusty-csv stats examples/demo.csv
rusty-csv eval examples/demo.csv '=LET(x, SUM(D1:D10), y, x * 2, y + 1)'
rusty-csv eval examples/demo.csv '=SUMIFS(D1:D10,C1:C10,"North",D1:D10,">=10")'
rusty-csv pivot examples/demo.csv region,in_stock qty --agg sum,avg,min,max,count,median
rusty-csv chart examples/demo.csv region qty --agg sum --top 10
rusty-csv crosstab examples/demo.csv region in_stock qty sum
rusty-csv join left.csv right.csv id --how left
rusty-csv svgchart examples/demo.csv pie region qty > pie.svg
rusty-csv svgchart examples/demo.csv line region qty > line.svg
rusty-csv svgchart examples/demo.csv scatter qty unit_price > scatter.svg
rusty-csv xlsxchart examples/demo.csv region qty chart.xlsx --kind col
rusty-csv export examples/demo.csv html --chart region qty > report.html
rusty-csv np corr examples/demo.csv qty,unit_price,discount
rusty-csv np export-npz examples/demo.csv demo.npz
rusty-csv ml ols examples/demo.csv qty,discount unit_price
rusty-csv ml kmeans examples/demo.csv qty,unit_price 3 --device auto
rusty-csv ml bench 1024
rusty-csv ai ask examples/demo.csv --ollama llama3.2 "average qty by region"
rusty-csv diff old.csv new.csv
rusty-csv profile examples/demo.csv
rusty-csv goalseek model.csv A1 B1 100
rusty-csv sql examples/demo.csv "SELECT region, SUM(qty) AS total, MEDIAN(qty) AS med FROM t GROUP BY region ORDER BY total DESC"
rusty-csv anomaly examples/demo.csv unit_price --threshold 3.5 --top 10
rusty-csv forecast examples/demo.csv qty --steps 5
rusty-csv pca examples/demo.csv qty,unit_price,discount --components 2
rusty-csv hist examples/demo.csv unit_price --bins 10
rusty-csv eda examples/demo.csv
rusty-csv freq examples/demo.csv region --top 10
rusty-csv rolling examples/demo.csv qty 5 --op mean
rusty-csv plot examples/demo.csv scatter qty unit_price
rusty-csv automl examples/demo.csv unit_price
rusty-csv fuzzydedup customers.csv name --threshold 0.85
rusty-csv fuzzyjoin left.csv name right.csv company --threshold 0.82
rusty-csv page huge_10m.csv --offset 2500000 --rows 25
rusty-csv solver model.csv C1 max A1,B1 --where "D1<=10;E1<=8;A1>=0;B1>=0"
rusty-csv datatable model.csv C1 A1 1,2,3 B1 10:30:10
rusty-csv xlsxmeta report.xlsx
rusty-csv evalnamed report.xlsx "=PRICE_CELL*(1+TAX_RATE)"
rusty-csv parquetinfo data.parquet
rusty-csv convert sales.csv sales.parquet
```

### MCP Server (Agent-Driven)

Starts a zero-dependency stdio JSON-RPC 2.0 MCP server exposing 42 spreadsheet tools (`sheet_info`, `read_range`, `set_cell`, `eval_formula`, `list_functions`, `fill_down`, `sort_sheet`, `filter_rows`, `pivot_table`, `pivot_multi`, `crosstab`, `np_corr`, `ml_ols`, `ml_kmeans`, `sparkline`, `svg_chart`, `xlsx_chart`, `data_quality`, `ai_clean_suggestions`, `diagnose_cell`, `goal_seek`, `sql_query`, `anomaly_detect`, `ts_forecast`, `ml_pca`, `insert_row`, `delete_row`, `auto_eda`, `value_counts`, `rolling_stats`, `braille_plot`, `ml_automl`, `fuzzy_dedup`, `fuzzy_join`, `sheet_diff`, `paged_read`, `solve_model`, `data_table`, `xlsx_inspect_meta`, `xlsx_export_rich`, `parquet_info`, `export_sheet`) with a canonicalized path-traversal guard on `export_sheet`, `svg_chart`, `xlsx_chart`, `sql_query` `JOIN`, `fuzzy_join`, `sheet_diff`, `paged_read`, `xlsx_inspect_meta`, `xlsx_export_rich`, and `parquet_info`, and sub-millisecond viewport-only 1M-row `read_range`/`set_cell`:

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

- **`.xlsx` fidelity:** exports bold shaded headers, thin borders, frozen header row, auto-sized column widths, row-shifted formulas (`xl/styles.xml`), and native OOXML `DrawingML` embedded `col`/`bar`/`line`/`pie` charts via `xlsxchart`; reads stored (method 0) & DEFLATE (method 8) multi-sheet workbooks. Does not preserve arbitrary Excel themes or pivot caches.
- **Function coverage:** 485 standard Excel worksheet functions (~100% of Excel's ~480 core library; cloud/Windows-only functions like `STOCKHISTORY`, `CUBE*`, and `BAHTTEXT` are out of scope).
- **UI / collaboration:** TUI + CLI + MCP only (no web/desktop GUI, VBA macros, or real-time multi-user co-editing).

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo bench
```

## License

Dual-licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
