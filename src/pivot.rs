//! Multi-column, multi-aggregation `PivotTable` engine over columnar [`Table`]
//! and in-memory [`Sheet`] sources.

use std::collections::BTreeMap;

use crate::domain::address::col_to_index;
use crate::domain::formula::Value;
use crate::domain::sheet::{CellEntry, Sheet};
use crate::domain::table::{ColumnData, Table};
use crate::error::{AppError, AppResult};
use crate::formula::{eval_sheet_all, format_value};

const KEY_SEP: char = '\x1f';

/// Supported `PivotTable` aggregation functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PivotAgg {
    Sum,
    Avg,
    Count,
    Min,
    Max,
    Median,
}

impl PivotAgg {
    pub fn parse(text: &str) -> AppResult<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "sum" => Ok(Self::Sum),
            "avg" | "mean" | "average" => Ok(Self::Avg),
            "count" | "cnt" => Ok(Self::Count),
            "min" => Ok(Self::Min),
            "max" => Ok(Self::Max),
            "median" | "med" => Ok(Self::Median),
            other => Err(AppError::InvalidInput(format!(
                "unknown pivot agg '{other}' (use sum, avg, count, min, max, median)"
            ))),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Avg => "avg",
            Self::Count => "count",
            Self::Min => "min",
            Self::Max => "max",
            Self::Median => "median",
        }
    }
}

/// Parse a comma-separated list of aggregations (e.g. `"sum,avg,count"`).
pub fn parse_agg_list(spec: &str) -> AppResult<Vec<PivotAgg>> {
    let aggs: Vec<PivotAgg> = spec
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(PivotAgg::parse)
        .collect::<AppResult<_>>()?;
    if aggs.is_empty() {
        return Err(AppError::InvalidInput(
            "expected at least one pivot aggregation".to_owned(),
        ));
    }
    Ok(aggs)
}

#[derive(Default)]
struct PivotAcc {
    sum: f64,
    min: Option<f64>,
    max: Option<f64>,
    num_count: usize,
    row_count: usize,
    samples: Vec<f64>,
}

impl PivotAcc {
    fn push(&mut self, val: Option<f64>, keep_samples: bool) {
        self.row_count += 1;
        if let Some(n) = val.filter(|v| v.is_finite()) {
            self.sum += n;
            self.num_count += 1;
            self.min = Some(self.min.map_or(n, |m| m.min(n)));
            self.max = Some(self.max.map_or(n, |m| m.max(n)));
            if keep_samples {
                self.samples.push(n);
            }
        }
    }

    fn metric(&mut self, agg: PivotAgg) -> f64 {
        match agg {
            PivotAgg::Sum => self.sum,
            PivotAgg::Avg => {
                if self.num_count == 0 {
                    0.0
                } else {
                    self.sum / usize_to_f64(self.num_count)
                }
            }
            PivotAgg::Count => usize_to_f64(self.row_count),
            PivotAgg::Min => self.min.unwrap_or(0.0),
            PivotAgg::Max => self.max.unwrap_or(0.0),
            PivotAgg::Median => {
                if self.samples.is_empty() {
                    return 0.0;
                }
                self.samples.sort_by(f64::total_cmp);
                let mid = self.samples.len() / 2;
                if self.samples.len().is_multiple_of(2) {
                    f64::midpoint(self.samples[mid - 1], self.samples[mid])
                } else {
                    self.samples[mid]
                }
            }
        }
    }
}

/// Build a multi-column, multi-aggregation `PivotTable` directly over a
/// columnar [`Table`] without materializing a full `Sheet`.
pub fn pivot_table_multi(
    table: &Table,
    group_cols: &[&str],
    value_col: &str,
    aggs: &[PivotAgg],
) -> AppResult<Sheet> {
    if group_cols.is_empty() {
        return Err(AppError::InvalidInput(
            "pivot requires at least one group column".to_owned(),
        ));
    }
    if aggs.is_empty() {
        return Err(AppError::InvalidInput(
            "pivot requires at least one aggregation".to_owned(),
        ));
    }
    let g_idxs: Vec<usize> = group_cols
        .iter()
        .map(|g| find_table_col(table, g))
        .collect::<AppResult<_>>()?;
    let v_idx = find_table_col(table, value_col)?;
    let cols = table.columns();
    let keep_samples = aggs.contains(&PivotAgg::Median);
    let mut groups: BTreeMap<String, PivotAcc> = BTreeMap::new();
    let nrows = table.nrows();
    for r in 0..nrows {
        let key = build_table_key(cols, &g_idxs, r);
        let val = col_val_f64(&cols[v_idx], r);
        groups.entry(key).or_default().push(val, keep_samples);
    }
    let schema_cols = table.schema().columns();
    let g_names: Vec<String> = g_idxs
        .iter()
        .map(|&i| schema_cols[i].name.clone())
        .collect();
    let v_name = &schema_cols[v_idx].name;
    Ok(finalize_sheet(g_names, v_name, aggs, groups))
}

/// Build a multi-column, multi-aggregation `PivotTable` over an in-memory [`Sheet`].
pub fn pivot_sheet_multi(
    sheet: &Sheet,
    group_cols: &[&str],
    value_col: &str,
    aggs: &[PivotAgg],
) -> AppResult<Sheet> {
    if group_cols.is_empty() || aggs.is_empty() {
        return Err(AppError::InvalidInput(
            "pivot requires group column(s) and aggregation(s)".to_owned(),
        ));
    }
    let g_idxs: Vec<usize> = group_cols
        .iter()
        .map(|g| sheet.find_column(g))
        .collect::<AppResult<_>>()?;
    let v_idx = sheet.find_column(value_col)?;
    let matrix = eval_sheet_all(sheet);
    let keep_samples = aggs.contains(&PivotAgg::Median);
    let mut groups: BTreeMap<String, PivotAcc> = BTreeMap::new();
    for row in &matrix {
        let mut key = String::new();
        for (pos, &gi) in g_idxs.iter().enumerate() {
            if pos > 0 {
                key.push(KEY_SEP);
            }
            key.push_str(&format_value(&row[gi]));
        }
        let val = match row[v_idx] {
            Value::Number(n) if n.is_finite() => Some(n),
            _ => None,
        };
        groups.entry(key).or_default().push(val, keep_samples);
    }
    let g_names: Vec<String> = g_idxs.iter().map(|&i| sheet.headers()[i].clone()).collect();
    Ok(finalize_sheet(
        g_names,
        &sheet.headers()[v_idx],
        aggs,
        groups,
    ))
}

fn finalize_sheet(
    mut headers: Vec<String>,
    val_name: &str,
    aggs: &[PivotAgg],
    groups: BTreeMap<String, PivotAcc>,
) -> Sheet {
    let g_count = headers.len();
    for &agg in aggs {
        if agg == PivotAgg::Count {
            headers.push("count".to_owned());
        } else {
            headers.push(format!("{}_{val_name}", agg.label()));
        }
    }
    let mut rows = Vec::with_capacity(groups.len());
    for (key, mut acc) in groups {
        let mut row = Vec::with_capacity(g_count + aggs.len());
        for part in key.split(KEY_SEP) {
            row.push(CellEntry::Value(Value::Text(part.to_owned())));
        }
        for &agg in aggs {
            row.push(CellEntry::Value(Value::Number(acc.metric(agg))));
        }
        rows.push(row);
    }
    Sheet::new(headers, rows)
}

fn build_table_key(cols: &[ColumnData], g_idxs: &[usize], row: usize) -> String {
    let mut key = String::new();
    for (pos, &ci) in g_idxs.iter().enumerate() {
        if pos > 0 {
            key.push(KEY_SEP);
        }
        match &cols[ci] {
            ColumnData::Text(v) => key.push_str(&v[row]),
            ColumnData::Int(v) => key.push_str(&v[row].to_string()),
            ColumnData::Float(v) => key.push_str(&v[row].to_string()),
            ColumnData::Bool(v) => key.push_str(if v[row] { "TRUE" } else { "FALSE" }),
            ColumnData::Date(v) => key.push_str(&v[row].to_string()),
        }
    }
    key
}

fn col_val_f64(col: &ColumnData, row: usize) -> Option<f64> {
    match col {
        ColumnData::Int(v) => Some(i64_to_f64(v[row])),
        ColumnData::Float(v) => v[row].is_finite().then_some(v[row]),
        _ => None,
    }
}

fn find_table_col(table: &Table, selector: &str) -> AppResult<usize> {
    let cols = table.schema().columns();
    if let Some(pos) = cols
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(selector))
    {
        return Ok(pos);
    }
    if let Some(idx) = col_to_index(selector)
        && idx < cols.len()
    {
        return Ok(idx);
    }
    Err(AppError::InvalidInput(format!(
        "unknown column '{selector}'"
    )))
}

fn usize_to_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn i64_to_f64(v: i64) -> f64 {
    // ALLOW: spreadsheet Value::Number is f64 (matches TableResolver).
    #[allow(clippy::cast_precision_loss)]
    {
        v as f64
    }
}

#[cfg(test)]
mod tests {
    use super::{PivotAgg, parse_agg_list, pivot_sheet_multi, pivot_table_multi};
    use crate::domain::cell::ColumnType;
    use crate::domain::schema::{ColumnDef, Schema};
    use crate::domain::sheet::Sheet;
    use crate::domain::table::{ColumnData, Table};
    use crate::error::AppResult;
    use crate::formula::eval_sheet_all;

    #[test]
    fn multi_group_multi_agg_matches_table_and_sheet() -> AppResult<()> {
        let schema = Schema::new(vec![
            ColumnDef {
                name: "region".to_owned(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "cat".to_owned(),
                kind: ColumnType::Text,
            },
            ColumnDef {
                name: "qty".to_owned(),
                kind: ColumnType::Int,
            },
        ])?;
        let table = Table::new(
            schema,
            vec![
                ColumnData::Text(vec![
                    "East".into(),
                    "East".into(),
                    "East".into(),
                    "West".into(),
                ]),
                ColumnData::Text(vec!["A".into(), "A".into(), "A".into(), "B".into()]),
                ColumnData::Int(vec![10, 20, 60, 5]),
            ],
        )?;
        let aggs = parse_agg_list("sum,avg,min,max,count,median")?;
        let pt = pivot_table_multi(&table, &["region", "cat"], "qty", &aggs)?;
        let ps = pivot_sheet_multi(&Sheet::from_table(&table), &["region", "cat"], "qty", &aggs)?;
        assert_eq!(pt.headers(), ps.headers());
        assert_eq!(eval_sheet_all(&pt), eval_sheet_all(&ps));
        assert_eq!(pt.nrows(), 2);
        let vals = eval_sheet_all(&pt);
        assert_eq!(vals[0][2], crate::domain::formula::Value::Number(90.0));
        assert_eq!(vals[0][3], crate::domain::formula::Value::Number(30.0));
        assert_eq!(vals[0][7], crate::domain::formula::Value::Number(20.0));
        assert!(aggs.contains(&PivotAgg::Median));
        Ok(())
    }
}
