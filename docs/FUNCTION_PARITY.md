# rusty-csv — Formula Function Parity

Tracks implemented Excel worksheet functions by wave and category against
`docs/ARCHITECTURE.md` §7 and `docs/EXCEL_FEATURES.md` §4.

## Summary

| Wave | Implemented | Target | Coverage |
|------|-------------|--------|----------|
| **Wave 1 (core)** | 36 | 36 | **100%** |
| **Wave 2–10 (incl. LAMBDA/365/DB/bond/matrix/Bessel/compat/dists/complex/eng)** | 449 | — | — |
| **Total implemented** | **485** | ~480 Excel total | **~100%** |

> Wave 1 is complete (100%), plus Wave 2 and Wave 3 math, trig, hyperbolic,
> combinatorics, bitwise, stats, text, date/time, financial (`IRR`, `NPER`,
> `RATE`, `DDB`, `SYD`, `EFFECT`, `NOMINAL`), choice, and info functions,
> dotted modern Excel names (`STDEV.P`, `STDEV.S`, `VAR.P`, `VAR.S`, `MODE.SNGL`,
> `QUARTILE.INC`, `CEILING.MATH`), operators `^`, `&`, `%`, `$A$1`, `""`, and
> cross-sheet `Sheet2!A1`.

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
| Wave 3 Math/Trig/Bitwise | `PI`, `RADIANS`, `DEGREES`, `ASIN`, `ACOS`, `ATAN`, `ATAN2`, `SINH`, `COSH`, `TANH`, `LOG`, `CEILING`, `CEILING.MATH`, `MROUND`, `EVEN`, `ODD`, `QUOTIENT`, `COMBIN`, `PERMUT`, `BITAND`, `BITOR`, `BITXOR`, `BASE` | `formula::wave3_math` |
| Wave 3 Stats | `PRODUCT`, `GEOMEAN`, `HARMEAN`, `AVEDEV`, `DEVSQ`, `STDEVP`, `STDEV.P`, `STDEV.S`, `VARP`, `VAR.P`, `VAR.S`, `SKEW`, `KURT`, `MODE`, `MODE.SNGL`, `QUARTILE`, `QUARTILE.INC`, `COUNTBLANK`, `AVERAGEA`, `MAXA`, `MINA`, `SUMPRODUCT` | `formula::wave3_stats` |
| Wave 3 Text/Date | `EXACT`, `REPLACE`, `CHAR`, `UNICHAR`, `CODE`, `UNICODE`, `T`, `N`, `DOLLAR`, `FIXED`, `NUMBERVALUE`, `HOUR`, `MINUTE`, `SECOND`, `TIME`, `NETWORKDAYS`, `DATEDIF`, `ISOWEEKNUM` | `formula::wave3_text_date` |
| Wave 3 Financial/Logic/Info | `IRR`, `XIRR`, `NPER`, `RATE`, `EFFECT`, `NOMINAL`, `DDB`, `SYD`, `CHOOSE`, `TYPE`, `ISEVEN`, `ISODD`, `ISLOGICAL`, `RANK.EQ`, `TEXTSPLIT`, `LET`, `INDIRECT`, `OFFSET` | `formula::wave3_fin_logic` / `meta_fns` |
| Wave 4 Excel 365 & Compat | `LAMBDA`, `MAP`, `REDUCE`, `SCAN`, `BYROW`, `SUBTOTAL`, `AGGREGATE`, `RANK.AVG`, `TRANSPOSE`, `#` spill ref, `@` implicit intersection, `NamedRanges` | `formula::lambda` / `wave4_compat` / `named` |
| Wave 5 Conditional & Lookups | `AVERAGEIFS`, `MAXIFS`, `MINIFS`, `HLOOKUP`, `XMATCH` | `formula::wave5_cond` |
| Wave 5 Excel 365 Arrays | `SEQUENCE`, `TAKE`, `DROP`, `VSTACK`, `HSTACK`, `TOCOL`, `TOROW`, `CHOOSEROWS`, `CHOOSECOLS` | `formula::wave5_arrays` |
| Wave 5 Regression & Percentiles | `COVARIANCE.P`, `COVARIANCE.S`, `CORREL`, `SLOPE`, `INTERCEPT`, `RSQ`, `STEYX`, `FORECAST`, `FORECAST.LINEAR`, `PERCENTILE.INC`, `PERCENTILE.EXC`, `QUARTILE.EXC`, `PERCENTRANK`, `PERCENTRANK.INC`, `STANDARDIZE`, `FISHER`, `FISHERINV` | `formula::wave5_stats` |
| Wave 5 Normal Distributions | `NORM.DIST`, `NORM.S.DIST`, `NORM.INV`, `NORM.S.INV`, `CONFIDENCE.NORM` | `formula::wave5_dist` |
| Wave 5 Eng, Text, Date, Info | `CONVERT`, `ROMAN`, `ARABIC`, `DELTA`, `GESTEP`, `ARRAYTOTEXT`, `VALUETOTEXT`, `WEEKNUM`, `WORKDAY`, `DATEVALUE`, `TIMEVALUE`, `ISERR`, `ISNONTEXT`, `ERROR.TYPE`, `NA` | `formula::wave5_misc` / `wave5_eng` |
| Wave 6 Discrete & Gamma/Lognorm | `BINOM.DIST`, `BINOM.DIST.RANGE`, `POISSON.DIST`, `HYPGEOM.DIST`, `NEGBINOM.DIST`, `EXPON.DIST`, `WEIBULL.DIST`, `LOGNORM.DIST`, `LOGNORM.INV`, `GAMMA`, `GAMMALN` | `formula::wave6_dist` |
| Wave 6 Continuous Distributions | `GAMMA.DIST`, `CHISQ.DIST`, `CHISQ.DIST.RT`, `T.DIST`, `T.DIST.2T`, `T.DIST.RT`, `F.DIST`, `F.DIST.RT`, `BETA.DIST` | `formula::wave6_cont` |
| Wave 6 Financial & Paired-Array | `XNPV`, `MIRR`, `IPMT`, `PPMT`, `CUMIPMT`, `CUMPRINC`, `PDURATION`, `RRI`, `FVSCHEDULE`, `DOLLARDE`, `DOLLARFR`, `SUMX2MY2`, `SUMX2PY2`, `SUMXMY2`, `TRIMMEAN`, `FACTDOUBLE`, `MULTINOMIAL` | `formula::wave6_fin` / `wave6_math` |
| Structured References | `Table[Col]`, `[Col]`, `[@Col]` (expanded outside string literals before lexing) | `formula::table_ref` |
| Wave 7 Base Conversion | `BIN2DEC`, `BIN2HEX`, `BIN2OCT`, `DEC2BIN`, `DEC2HEX`, `DEC2OCT`, `HEX2BIN`, `HEX2DEC`, `HEX2OCT`, `OCT2BIN`, `OCT2DEC`, `OCT2HEX` | `formula::wave7_base` |
| Wave 7 Complex Numbers | `COMPLEX`, `IMREAL`, `IMAGINARY`, `IMABS`, `IMARGUMENT`, `IMCONJUGATE`, `IMSUM`, `IMSUB`, `IMPRODUCT`, `IMDIV`, `IMEXP`, `IMLN`, `IMSQRT`, `IMPOWER` | `formula::wave7_complex` |
| Wave 7 Trig, ERF, Intl Dates | `CSC`, `SEC`, `COT`, `ACOT`, `ACOTH`, `CSCH`, `SECH`, `COTH`, `ASINH`, `ACOSH`, `ATANH`, `ERF`, `ERF.PRECISE`, `ERFC`, `ERFC.PRECISE`, `SQRTPI`, `DECIMAL`, `SERIESSUM`, `YEARFRAC`, `DAYS360`, `WORKDAY.INTL`, `NETWORKDAYS.INTL` | `formula::wave7_math` |
| Wave 8 Database (`D*`) | `DSUM`, `DAVERAGE`, `DCOUNT`, `DCOUNTA`, `DMIN`, `DMAX`, `DPRODUCT`, `DGET` | `formula::wave8_db` |
| Wave 8 Bonds, T-Bills, Depr | `DB`, `ISPMT`, `DISC`, `INTRATE`, `RECEIVED`, `TBILLPRICE`, `TBILLYIELD`, `TBILLEQ`, `PRICEMAT`, `YIELDMAT`, `ACCRINTM` | `formula::wave8_fin` |
| Wave 8 Inverse Dists & Tests | `PHI`, `GAUSS`, `SKEW.P`, `STDEVA`, `STDEVPA`, `VARA`, `VARPA`, `MODE.MULT`, `PERCENTRANK.EXC`, `Z.TEST`, `T.TEST`, `CHISQ.INV`, `CHISQ.INV.RT`, `T.INV`, `T.INV.2T`, `GAMMA.INV` | `formula::wave8_stat2` |
| Wave 8 Reference Metadata | `ADDRESS`, `ROW`, `COLUMN`, `ROWS`, `COLUMNS` | `formula::wave8_util` |
| Wave 9 Math, Bitwise & Complex | `TRUE`, `FALSE`, `CONCATENATE`, `BITLSHIFT`, `BITRSHIFT`, `FLOOR.MATH`, `FLOOR.PRECISE`, `CEILING.PRECISE`, `ISO.CEILING`, `COMBINA`, `PERMUTATIONA`, `IMCOS`, `IMSIN`, `IMTAN`, `IMCOSH`, `IMSINH`, `IMLOG10`, `IMLOG2` | `formula::wave9_math` |
| Wave 9 Inverse Dists & Tests | `GAMMALN.PRECISE`, `BETA.INV`, `F.INV`, `F.INV.RT`, `BINOM.INV`, `CRITBINOM`, `CONFIDENCE.T`, `PEARSON`, `COVAR`, `CHISQ.TEST`, `F.TEST`, `PROB`, `FREQUENCY`, `TREND` | `formula::wave9_stat_inv` / `wave9_stat` |
| Wave 9 Excel 365, Disc & Rand | `BYCOL`, `MAKEARRAY`, `LOOKUP`, `SORTBY`, `EXPAND`, `WRAPROWS`, `WRAPCOLS`, `PRICEDISC`, `YIELDDISC`, `COUPNUM`, `COUPDAYS`, `RAND`, `RANDBETWEEN` | `formula::wave9_365` / `lambda` |
| Wave 10 Legacy Compat Aliases | `BETADIST`, `BETAINV`, `BINOMDIST`, `CHIDIST`, `CHIINV`, `CHITEST`, `CONFIDENCE`, `EXPONDIST`, `FDIST`, `FINV`, `FTEST`, `GAMMADIST`, `GAMMAINV`, `HYPGEOMDIST`, `LOGINV`, `LOGNORMDIST`, `NEGBINOMDIST`, `NORMDIST`, `NORMINV`, `NORMSDIST`, `NORMSINV`, `POISSON`, `TDIST`, `TINV`, `TTEST`, `WEIBULL`, `ZTEST` | `formula::wave10_compat` |
| Wave 10 Complex Recip & Bessel | `IMCSC`, `IMCSCH`, `IMSEC`, `IMSECH`, `IMCOT`, `BESSELI`, `BESSELJ`, `BESSELK`, `BESSELY` | `formula::wave10_eng` |
| Wave 10 Matrix, Arrays & Reg | `MUNIT`, `MDETERM`, `MINVERSE`, `MMULT`, `RANDARRAY`, `TRIMRANGE`, `PERCENTOF`, `LINEST`, `LOGEST`, `GROWTH`, `GROUPBY` | `formula::wave10_matrix` / `wave10_reg` |
| Wave 10 Bonds & Depr | `ACCRINT`, `AMORDEGRC`, `AMORLINC`, `COUPDAYBS`, `COUPDAYSNC`, `COUPNCD`, `COUPPCD`, `DURATION`, `MDURATION`, `PRICE`, `VDB`, `YIELD` | `formula::wave10_fin` |
| Wave 10 DB Stats, Byte-Text & Info | `DVAR`, `DVARP`, `DSTDEV`, `DSTDEVP`, `LENB`, `LEFTB`, `RIGHTB`, `MIDB`, `FINDB`, `SEARCHB`, `REPLACEB`, `ENCODEURL`, `HYPERLINK`, `AREAS`, `ISREF`, `ISFORMULA`, `ISOMITTED`, `SHEET`, `SHEETS`, `CELL`, `INFO` | `formula::wave8_db` / `wave10_db_text` |

## Upcoming Waves

- **Wave 2:** dynamic arrays (`FILTER`, `SORT`, `UNIQUE`, `#`, `@`), stats
  (`STDEV`, `VAR`, `PERCENTILE`, `RANK`, `LARGE`, `SMALL`), text (`FIND`,
  `SEARCH`, `PROPER`, `TEXTBEFORE`, `TEXTAFTER`, `VALUE`), date (`DATEDIF`,
  `EOMONTH`, `EDATE`, `WEEKDAY`, `NETWORKDAYS`), logical (`IFS`, `SWITCH`,
  `IFNA`, `XOR`, `LET`), information (`ISBLANK`, `ISNUMBER`, `ISTEXT`, `ISERROR`).
- **Wave 3:** financial (`PV`, `FV`, `PMT`, `NPV`, `IRR`), engineering
  (`CONVERT`, base conversions), legacy database (`DSUM`, `DCOUNT`), `LAMBDA`.
