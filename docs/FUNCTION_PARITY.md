# rusty-csv — Formula Function Parity

Tracks implemented Excel worksheet functions by wave and category against
`docs/ARCHITECTURE.md` §7 and `docs/EXCEL_FEATURES.md` §4.

## Summary

| Wave | Implemented | Target | Coverage |
|------|-------------|--------|----------|
| **Wave 1 (core)** | 36 | 36 | **100%** |
| **Wave 2 + extras** | 58 | — | — |
| **Total implemented** | **94** | ~480 Excel total | **~19.6%** |

> Wave 1 is complete (100%), plus 47 Wave-2/financial/math/trig functions and
> operators `^`, `&`, `%`, `$A$1`, `""`, and cross-sheet `Sheet2!A1`.

## Wave 1 Status

| Category | Function | Status | Module |
|----------|----------|--------|--------|
| Math & Agg | `SUM` | done | `formula::function` + `formula::pushdown` |
| Math & Agg | `AVERAGE` | done | `formula::function` + `formula::pushdown` |
| Math & Agg | `COUNT` | done | `formula::function` + `formula::pushdown` |
| Math & Agg | `MIN` | done | `formula::function` + `formula::pushdown` |
| Math & Agg | `MAX` | done | `formula::function` + `formula::pushdown` |
| Math & Agg | `ROUND` | done | `formula::builtins` |
| Math & Agg | `ABS` | done | `formula::builtins` |
| Math & Agg | `MOD` | done | `formula::builtins` |
| Logical | `IF` | done | `formula::evaluator` (short-circuit) |
| Logical | `IFERROR` | done | `formula::evaluator` (short-circuit) |
| Logical | `AND` | done | `formula::function` |
| Logical | `OR` | done | `formula::function` |
| Logical | `NOT` | done | `formula::function` |
| Text | `CONCAT` | done | `formula::function` |
| Text | `TEXTJOIN` | done | `formula::wave1` |
| Text | `LEN` | done | `formula::function` |
| Text | `TRIM` | done | `formula::function` |
| Text | `LEFT` | done | `formula::builtins` |
| Text | `RIGHT` | done | `formula::builtins` |
| Text | `MID` | done | `formula::builtins` |
| Text | `SUBSTITUTE` | done | `formula::builtins` |
| Text | `TEXT` | done | `formula::wave1` |
| Date & Time | `DATE` | done | `formula::builtins` |
| Date & Time | `TODAY` | done | `formula::wave1` (clock-injected) |
| Date & Time | `NOW` | done | `formula::wave1` (clock-injected) |
| Lookup | `VLOOKUP` | done | `formula::lookup` |
| Lookup | `XLOOKUP` | done | `formula::lookup` |
| Lookup | `INDEX` | done | `formula::lookup` |
| Lookup | `MATCH` | done | `formula::lookup` |
| Conditional | `COUNTIF` / `COUNTIFS` | done | `formula::cond_agg` |
| Conditional | `SUMIF` / `SUMIFS` | done | `formula::cond_agg` |
| Dynamic Array | `FILTER` | done | `formula::dynamic` (`Value::Array`) |
| Dynamic Array | `SORT` | done | `formula::dynamic` (`Value::Array`) |
| Dynamic Array | `UNIQUE` | done | `formula::dynamic` (`Value::Array`) |

## Implemented Beyond Wave 1

| Category | Functions | Module |
|----------|-----------|--------|
| Stats | `COUNTA`, `MEDIAN` | `formula::builtins` |
| Math | `INT`, `FLOOR`, `SQRT` | `formula::builtins` |
| Text | `UPPER`, `LOWER` | `formula::function` |
| Date | `YEAR`, `MONTH`, `DAY` | `formula::builtins` |
| Conditional | `AVERAGEIF` | `formula::cond_agg` |
| Wave 2 Stats | `VAR`, `STDEV`, `PERCENTILE`, `RANK`, `LARGE`, `SMALL` | `formula::wave2` |
| Wave 2 Text | `FIND`, `SEARCH`, `PROPER`, `TEXTBEFORE`, `TEXTAFTER`, `VALUE`, `CLEAN`, `REPT` | `formula::wave2` |
| Wave 2 Date | `EOMONTH`, `EDATE`, `WEEKDAY`, `DAYS` | `formula::wave2` |
| Wave 2 Logical/Info | `IFS`, `IFNA`, `SWITCH`, `XOR`, `ISBLANK`, `ISNUMBER`, `ISTEXT`, `ISERROR`, `ISNA` | `formula::wave2_ext` |
| Financial | `PV`, `FV`, `PMT`, `NPV`, `SLN` | `formula::wave2_math_fin` |
| Math & Rounding | `ROUNDUP`, `ROUNDDOWN`, `TRUNC`, `SIGN`, `POWER`, `EXP`, `LN`, `LOG10`, `GCD`, `LCM`, `FACT`, `SUMSQ` | `formula::wave2_math_fin` |
| Trig | `SIN`, `COS`, `TAN` | `formula::wave2_math_fin` |

## Upcoming Waves

- **Wave 2:** dynamic arrays (`FILTER`, `SORT`, `UNIQUE`, `#`, `@`), stats
  (`STDEV`, `VAR`, `PERCENTILE`, `RANK`, `LARGE`, `SMALL`), text (`FIND`,
  `SEARCH`, `PROPER`, `TEXTBEFORE`, `TEXTAFTER`, `VALUE`), date (`DATEDIF`,
  `EOMONTH`, `EDATE`, `WEEKDAY`, `NETWORKDAYS`), logical (`IFS`, `SWITCH`,
  `IFNA`, `XOR`, `LET`), information (`ISBLANK`, `ISNUMBER`, `ISTEXT`, `ISERROR`).
- **Wave 3:** financial (`PV`, `FV`, `PMT`, `NPV`, `IRR`), engineering
  (`CONVERT`, base conversions), legacy database (`DSUM`, `DCOUNT`), `LAMBDA`.
