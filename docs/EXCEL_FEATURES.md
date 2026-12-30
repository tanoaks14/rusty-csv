# Microsoft Excel — Complete Feature Inventory

> **Purpose:** parity roadmap for `rusty-csv` (the AI-first "Excel killer").
> Every capability Microsoft Excel offers is catalogued here, tagged with the
> `rusty-csv` parity phase and, where relevant, the AI-first enhancement path.
>
> **Companion doc:** [`ARCHITECTURE.md`](./ARCHITECTURE.md) — how we build it.

## How to read this doc

**Parity phases** (see ARCHITECTURE.md §10 for the full roadmap):

| Tag | Meaning |
|-----|---------|
| **[P1]** | Engine & storage core (columnar format, benchmarks) |
| **[P2]** | Formula engine (types, AST, recalc, functions) |
| **[P3]** | Grid UI & editing (TUI spreadsheet, navigation, undo) |
| **[P4]** | Data management & formatting (sort/filter/validate/format/tables) |
| **[P5]** | AI-first layer (natural language, agentic assistance) |
| **[P6]** | Advanced analytics & beyond (pivot, ETL, charts, collab, web) |

**AI-first principle:** every feature gets a natural-language or agentic
enhancement path in P5+. The AI never auto-applies destructive changes —
it proposes diffs the user confirms.

---

## 1. Workbook & grid model

| Feature | Excel behaviour | rusty-csv plan | Phase |
|---|---|---|---|
| Grid size | 1,048,576 rows × 16,384 cols per sheet | **No hard row cap** — disk-backed columnar storage; target 100M+ rows | P1 |
| Multiple worksheets | Sheets/tabs: add, rename, colour, hide, move, copy, delete | Sheet model in storage, tab bar in TUI | P3 |
| Multiple workbooks | Open several files, window management | Multi-file sessions | P3 |
| Cell addressing | A1 notation, column letters ↔ indices, row numbers | Address newtype in domain | P2 |
| Named ranges / defined names | Global & sheet-scoped names used in formulas | Name registry | P2 |
| 3D references | `Sheet1:Sheet3!A1` cross-sheet aggregation | Range resolver | P2 |
| Freeze panes / split | Freeze rows/cols; 4-pane split windows | View state | P3 |
| Zoom | Per-sheet zoom (10–400%) | View state | P3 |
| Row/column resize, hide, autofit | Widths/heights, hide, auto-fit to content | Column/row metadata | P3 |
| Gridlines | Show/hide, colour | Render option | P3 |
| Selection model | Cell, row, col, range, non-contiguous (Ctrl+click), whole sheet | Selection type in domain | P3 |
| Navigation | Ctrl+arrow jump, Go To, name box, "last cell", End mode | Keyboard nav | P3 |
| Workspaces | Saved window/layout state per file | Session persistence | P6 |

## 2. Cell data types

| Feature | Notes | Phase |
|---|---|---|
| Numbers | int/float, precision, scientific display | P2 |
| Text / strings | Unicode, length limits, rich text (partial formatting) | P2 / P4 |
| Dates & times | Stored as serial numbers; display formats | P2 |
| Booleans | TRUE/FALSE | P2 |
| Error values | Typed: `#DIV/0!`, `#N/A`, `#NAME?`, `#NULL!`, `#NUM!`, `#REF!`, `#VALUE!`, `#CALC!`, `#SPILL!`, `#GETTING_DATA` | P2 |
| Blank | Distinct from empty string / zero | P2 |
| Formula results | Computed values with dependency tracking | P2 |
| Hyperlinks | Clickable links in cells | P4 |
| Cell comments / notes | Threaded notes, mentions | P5 |
| Type coercion rules | Excel's implicit text↔number↔date conversion | P2 |

## 3. Data entry & editing

| Feature | Excel behaviour | Phase |
|---|---|---|
| Cell editing | In-cell edit, F2, formula bar | P3 |
| Fill handle / autofill | Drag to extend series, copy, predict (days, numbers, custom lists) | P4 |
| Drag & drop | Move/cell data within sheet | P3 |
| Copy / paste / cut | Clipboard, paste special (values, formulas, formats, transpose, link) | P3 |
| Undo / redo | 100+ levels, operation-based | P3 (op-log model) |
| Find & replace | Within sheet/workbook, wildcard, match case, whole cell | P4 |
| Go To | Named range / address jump | P3 |
| Spell check | Dictionary + custom | P6 |
| AutoComplete | Dropdown suggestions for typed text | P5 (AI) |
| Flash Fill | Pattern-based auto-fill from examples | P5 (AI) |
| Data entry forms | Form view for record entry | P4 |
| Merge & center cells | Merge ranges, unmerge | P4 |
| Wrap text / shrink to fit | Cell text layout | P4 |
| Paste from other apps | CSV, TSV, HTML, clipboard formats | P1 (CSV import) |

## 4. Formulas & functions

Excel ships **480+ built-in functions**. rusty-csv tracks parity as a
**coverage percentage** (see `docs/FUNCTION_PARITY.md`, created in P2),
implemented in waves.

### 4.1 Language & mechanics

| Feature | Phase |
|---|---|
| Operators & precedence (`+ - * / ^ & = < > <> %`) | P2 |
| Relative / absolute / mixed references (`A1`, `$A$1`, `A$1`) | P2 |
| Structured references (Table columns `Table1[Col]`) | P4 |
| Array constants `{1,2;3,4}` | P2 |
| Implicit intersection operator `@` | P4 |
| Spill / dynamic-array `#` operator | P4 |
| Cross-sheet & workbook references | P2 / P6 |
| Circular references (iterative calc option) | P2 |

### 4.2 Function categories (representative — full list tracked in parity doc)

**Math & trig** — SUM, SUMIF, SUMIFS, SUMPRODUCT, PRODUCT, ROUND, ROUNDUP,
ROUNDDOWN, TRUNC, INT, MOD, ABS, SIGN, POWER, SQRT, EXP, LN, LOG, LOG10,
SIN, COS, TAN, ASIN, ACOS, ATAN, RADIANS, DEGREES, RAND, RANDBETWEEN,
MROUND, CEILING, FLOOR, GCD, LCM, FACT, DOUBLEFACT, SUMSQ, AGGREGATE, SUBTOTAL.
*Phase: P2 (wave 1: SUM, ROUND, ABS, MOD, POWER, SQRT, RAND)*

**Statistics** — AVERAGE, AVERAGEIF, AVERAGEIFS, COUNT, COUNTA, COUNTIF,
COUNTIFS, COUNTBLANK, COUNTUNIQUE, MAX, MIN, MEDIAN, MODE, MODE.MULT,
MODE.SNGL, LARGE, SMALL, PERCENTILE, PERCENTILE.INC, QUARTILE, STDEV,
STDEVA, STDEVP, VAR, VARP, CORREL, COVAR, SLOPE, INTERCEPT, RSQ,
FREQUENCY, RANK, RANK.EQ, PERCENTRANK, TRIMMEAN, GEOMEAN, HARMEAN,
AVEDEV, DEVSQ, NORM.DIST, NORM.S.DIST, BINO.DIST, POISSON, …
*Phase: P2 (wave 1–2)*

**Text** — CONCAT, CONCATENATE, TEXTJOIN, LEN, LEFT, RIGHT, MID, UPPER,
LOWER, PROPER, TRIM, CLEAN, SUBSTITUTE, REPLACE, FIND, SEARCH, TEXT,
VALUE, TEXTBEFORE, TEXTAFTER, SPLIT, JOIN, CHAR, CODE, REPT, NUMBERVALUE,
FIXED, DOLLAR, T, …
*Phase: P2 (wave 1: CONCAT, TEXTJOIN, LEN, TRIM, LEFT/RIGHT/MID, SUBSTITUTE, TEXT)*

**Date & time** — TODAY, NOW, DATE, TIME, YEAR, MONTH, DAY, HOUR, MINUTE,
SECOND, DATEDIF, DATEVALUE, TIMEVALUE, WEEKDAY, WEEKNUM, ISWEEKEND,
WORKDAY, WORKDAY.INTL, NETWORKDAYS, NETWORKDAYS.INTL, EOMONTH, EDATE,
DAYS, DAYS360, YEARFRAC, …
*Phase: P2 (wave 1–2)*

**Logical** — IF, IFERROR, IFNA, IFS, AND, OR, NOT, XOR, TRUE, FALSE,
SWITCH, LET.
*Phase: P2 (wave 1)*

**Lookup & reference** — VLOOKUP, HLOOKUP, INDEX, MATCH, LOOKUP, XLOOKUP,
XMATCH, CHOOSE, OFFSET, INDIRECT, ROW, ROWS, COLUMN, COLUMNS, TRANSPOSE,
HYPERLINK, FILTER, SORT, SORTBY, UNIQUE, SEQUENCE, RANDARRAY, MUNIT.
*Phase: P2 (wave 1: VLOOKUP, XLOOKUP, INDEX, MATCH, FILTER, SORT, UNIQUE)*

**Information** — ISBLANK, ISTEXT, ISNUMBER, ISLOGICAL, ISERROR, ISERR,
ISNA, ISNONTEXT, ISREF, TYPE, CELL, INFO, ERROR.TYPE.
*Phase: P2*

**Financial** — PV, FV, PMT, PPMT, IPMT, NPV, XNPV, IRR, XIRR, MIRR, RATE,
SLN, SYD, DB, CUMIPMT, CUMPRINC, EFFECT, NOMINAL, PDURATION, …
*Phase: P6*

**Engineering** — BIN2DEC, BIN2OCT, BIN2HEX, DEC2BIN…, HEX2DEC…,
CONVERT (unit conversion), COMPLEX, IMREAL, IMAGINARY, IMABS, …
*Phase: P6*

**Database (legacy)** — DSUM, DCOUNT, DAVERAGE, DMAX, DMIN, DPRODUCT,
DSTDEV, …
*Phase: P6 (low priority)*

**Web (legacy)** — FILTERXML, WEBSERVICE.
*Phase: P6 (sandboxed)*

**LAMBDA & custom functions** — LAMBDA, LET, BYROW, BYCOL, MAP, REDUCE,
SCAN, MAKEARRAY, user-defined functions.
*Phase: P4 (LAMBDA/LET) / P6 (UDF registry)*

### 4.3 Calculation engine behaviour

| Feature | Phase |
|---|---|
| Auto / manual / iterative calculation modes | P2 |
| Dependency graph (precedents & dependents tracing) | P2 |
| Incremental recalc on edit (topological) | P2 |
| "Evaluate formula" debugger (step through sub-expressions) | P4 |
| Watch window | P4 |
| Error propagation as values (never panic) | P2 |
| Volatile functions (RAND, NOW, TODAY) recalc policy | P2 |

## 5. Formatting & appearance

| Feature | Excel behaviour | Phase |
|---|---|---|
| Number formats | General, number, currency, accounting, date, time, percentage, scientific, text, **custom formats** (`#,##0.00`, `0.00"kg"`, …) | P4 |
| Thousands separator, decimal places | Format options | P4 |
| Font family, size, colour | Text styling | P4 |
| Bold / italic / underline / strikethrough | Text effects | P4 |
| Superscript / subscript | Text effects | P4 |
| Fill colour, gradients, patterns | Cell background | P4 |
| Borders | Cell border styles | P4 |
| Cell styles & themes | Named styles, theme colours/fonts | P4 |
| Alignment | Horizontal/vertical, indent, rotate/orient text | P4 |
| Merge & center | (see §3) | P4 |
| Row height / column width | Explicit + autofit | P3 |
| Format Painter | Copy formatting between cells | P4 |
| Clear formats | Reset cell formatting | P4 |
| Rich text in cell | Partial-cell formatting | P4 |

## 6. Conditional formatting

| Feature | Phase |
|---|---|
| Highlight cell rules (greater/less/equal/between/text contains…) | P4 |
| Top/Bottom rules | P4 |
| Data bars | P4 |
| Colour scales (2/3 colour) | P4 |
| Icon sets | P4 |
| Formula-based rules | P4 |
| Rule manager (order, stop-if-true) | P4 |
| **AI-first:** natural-language rule building ("red if sales < target") | P5 |

## 7. Tables & structured data

| Feature | Excel behaviour | Phase |
|---|---|---|
| Excel Tables (ListObjects) | Named table ranges, header row, auto-expansion | P4 |
| Banded rows/columns | Table style options | P4 |
| Total row | Aggregations in table footer | P4 |
| Structured references | `Table1[Column]` in formulas | P4 |
| External table data | Power Query sources | P6 |
| Slicers (tables & pivots) | Visual filter buttons | P6 |

## 8. Data management

| Feature | Excel behaviour | Phase |
|---|---|---|
| Sorting | Multi-level (up to 64 keys), custom lists, case | P4 |
| Filtering | AutoFilter dropdowns, advanced filter (criteria ranges) | P4 |
| Data validation | Lists, whole number, decimal, date, time, text length, custom formula; input messages; error alerts; circle invalid data | P4 |
| Remove duplicates | Dedup by selected columns | P4 |
| Text to columns | Split by delimiter/width | P4 |
| Fill series | Arithmetic/growth/date series | P4 |
| Grouping / outlining | Group rows/columns, subtotal levels | P4 |
| Subtotals | Automatic group subtotals | P4 |
| Consolidation | Merge ranges by position/category | P6 |
| **AI-first:** auto type inference, auto-clean suggestions, dedup detection | P5 |

## 9. Charts & visualization

| Feature | Phase |
|---|---|
| Column / bar / line / area / pie / doughnut | P6 |
| Scatter / bubble | P6 |
| Combo charts (mixed types, secondary axis) | P6 |
| Sparklines (in-cell mini charts) | P6 (TUI: unicode sparklines first) |
| Treemap / sunburst | P6 |
| Waterfall / funnel | P6 |
| Histogram / box & whisker / Pareto | P6 |
| Map (geo) charts | P6 |
| Stock / surface / radar | P6 |
| Chart formatting: axes, legends, titles, data labels, trendlines, error bars | P6 |
| Pivot charts | P6 |
| **AI-first:** "chart this data" NL → chart spec; anomaly highlight | P5 |

## 10. PivotTables & data model

| Feature | Excel behaviour | Phase |
|---|---|---|
| PivotTables | Rows/cols/values/filters, drag-drop layout, grouping, calculated fields/items, show-values-as, GETPIVOTDATA | P6 |
| Pivot charts | Chart bound to pivot | P6 |
| Slicers & timelines | Visual pivot filters | P6 |
| Power Pivot / data model | Relationships across tables, DAX measures, hierarchies, KPIs | P6 |
| Power View / Power Map (3D Maps) | Visual exploration | P6 (out of scope initially) |
| **AI-first:** NL → pivot layout ("show revenue by region per quarter") | P5/P6 |

## 11. Power Query / ETL

| Feature | Excel behaviour | Phase |
|---|---|---|
| Connect to sources | Files, databases, web, Azure, OData | P6 |
| Transform pipeline | Filter, sort, merge, append, group, pivot/unpivot, split, type change, custom columns | P6 |
| M language | Power Query formula language | P6 |
| Query folding | Push transformations to source | P6 |
| Refresh & parameter queries | Scheduled/manual refresh | P6 |
| **AI-first:** NL → query pipeline; schema-aware suggestions | P5/P6 |

## 12. What-if analysis & add-ins

| Feature | Excel behaviour | Phase |
|---|---|---|
| Goal Seek | Back-solve input for target output | P6 |
| Data tables (1D / 2D) | Scenario grids | P6 |
| Scenario Manager | Saved input scenarios | P6 |
| Solver add-in | Constrained optimization | P6 |
| Analysis ToolPak | Regression, ANOVA, sampling, etc. | P6 |
| Forecast Sheet | Exponential smoothing forecast + charts | P6 |
| **AI-first:** NL what-if ("what if costs rise 10%?") | P5 |

## 13. Automation & extensibility

| Feature | Excel behaviour | Phase |
|---|---|---|
| VBA macros | Visual Basic for Applications | P6 (compatibility goal: none initially) |
| Office Scripts | TypeScript cloud scripts | P6 |
| LAMBDA custom functions | In-sheet reusable logic | P4 |
| User-defined functions (registry) | Host-registered functions | P6 |
| Add-ins / Office Store | Extension framework | P6 |
| XLL / COM add-ins | Native extensions | P6 (out of scope) |
| **Scriptable CLI** | rusty-csv headless ops (import/query/export) | P1/P3 (our advantage) |

## 14. Collaboration & cloud

| Feature | Excel behaviour | Phase |
|---|---|---|
| Co-authoring / AutoSave | Real-time multi-user edit (OneDrive/SharePoint) | P6 (local-first first) |
| Sharing & permissions | Link/file permissions, view/edit | P6 |
| Threaded comments & @mentions | Discussion in cells | P5 |
| Version history | Restore past versions | P6 |
| Track changes (workbook) | Revision tracking | P6 |
| Presence / cursors | See other editors | P6 |
| Web & mobile versions | Cross-platform | P6 |
| **AI-first:** local-first privacy — data never leaves machine unless user configures remote provider | P5 (principle) |

## 15. Protection & security

| Feature | Excel behaviour | Phase |
|---|---|---|
| Sheet protection | Lock structure/cells, password | P4 |
| Workbook protection | Lock workbook structure | P4 |
| Allow edit ranges | Permission ranges | P6 |
| Cell locking | Lock/unlock per cell | P4 |
| Password-encrypt file | AES encryption | P6 |
| Sensitivity labels / IRM | Information rights | P6 (out of scope) |
| Digital signatures | Sign workbook | P6 |
| Protected View | Safe-open for external files | P4 |
| Macro security / Trust Center | Macro policy | P6 |
| **AI-first:** anomaly detection on edits, audit trail of AI-proposed changes | P5 |

## 16. Printing & export

| Feature | Excel behaviour | Phase |
|---|---|---|
| Page setup | Margins, orientation, paper size | P6 |
| Print area / print titles | Define printable ranges, repeating headers | P6 |
| Headers & footers | Page headers/footers | P6 |
| Scaling & page breaks | Fit-to-page, manual breaks | P6 |
| Print preview | WYSIWYG preview | P6 |
| Export PDF | PDF export | P6 |
| Export CSV / TSV / XLSX | Format conversion | P1 (CSV) / P6 (XLSX) |
| **AI-first:** NL export ("export filtered rows as JSON") | P5 |

## 17. Accessibility & UX

| Feature | Excel behaviour | Phase |
|---|---|---|
| Accessibility checker | Scan for issues, alternate text | P6 |
| Screen reader support | Narrate grid | P6 |
| Ribbon / toolbar customization | Customizable UI | P3 (TUI command palette) |
| Quick Access Toolbar | Pinned commands | P3 |
| Keyboard shortcuts | Full shortcut coverage | P3 |
| "Tell me" search box | Command search | P3 (command palette) |
| Templates | Document templates | P6 |
| Dark mode / themes | Appearance | P3 |
| Learn / training tools | In-app guidance | P6 |

## 18. AI features (modern Excel & our ambition)

| Feature | Excel (Copilot) | rusty-csv (AI-first) | Phase |
|---|---|---|---|
| NL → formula | Copilot suggests formulas | NL → formula with explanation + diff | P5 |
| NL → query/filter | Copilot in Excel | NL → filter/sort/pivot spec | P5 |
| Data cleaning | Suggestions | Auto type-inference, dedup, outlier detection (proposed diffs) | P5 |
| Formula explanation | — | Explain any formula in plain language | P5 |
| Error debugging | — | Diagnose `#REF!`/`#VALUE!` causes | P5 |
| "Ask your sheet" | Copilot chat | Chat over selection/sheet with summaries | P5 |
| Auto-sum / prediction | Intelligent recalc | Suggest sums, forecast series | P5 |
| Flash Fill | Pattern fill | ML-assisted pattern completion | P5 |
| Anomaly detection | — | Highlight outliers in columns | P5 |
| Local-first privacy | Cloud Copilot | **Pluggable provider: local model default, remote opt-in** | P5 (principle) |

---

## Parity phase summary

| Phase | Feature categories |
|---|---|
| **P1** | Storage engine, CSV import/export, no row cap |
| **P2** | Cell types, formula language, functions (waves), recalc engine, named ranges, 3D refs |
| **P3** | Grid UI, editing, navigation, undo/redo, freeze/zoom, command palette, dark mode |
| **P4** | Formatting, conditional formatting, tables, sort/filter/validation, dedup, text-to-columns, grouping, subtotals, fill handle, merge, rich text, sheet protection, LAMBDA/LET |
| **P5** | AI layer: NL→formula/query, cleaning, explanations, ask-your-sheet, anomaly detection, comments/mentions, AutoComplete, Flash Fill |
| **P6** | PivotTables, Power Query/ETL, charts, what-if, financial/engineering functions, collaboration, encryption, printing, XLSX, UDFs, web GUI |

**North star:** match Excel's *capability* set while exceeding it on
**speed with large data** (P1 columnar + SIMD) and **interaction** (P5 AI-first,
scriptable CLI). Parity is measured, not assumed — see `FUNCTION_PARITY.md` (P2)
and the benchmark suite (P1).