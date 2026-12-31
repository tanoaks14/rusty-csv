//! Zero-dependency stdio JSON-RPC 2.0 MCP server for agent-driven spreadsheets.
//!
//! Launch via `rusty-csv mcp <file.csv|file.rcf>`. Exposes 22 tools covering
//! inspection, formula evaluation, edits, fill-down, sorting, filtering,
//! pivot tables (incl. multi-key median), 2D crosstabs, `NumPy` correlations,
//! OLS/Ridge & K-Means ML (CPU/GPU), sparklines, SVG/XLSX charts, data quality,
//! AI cleaning proposals, debugging, Goal Seek, function listing, and
//! multi-format export (`.csv`/`.rcf`/`.xlsx`/`.json`/`.tsv`/`.html`).

mod json;
mod tools;
mod tools_ext;
mod tools_v4;
mod tools_v5;
mod tools_v6;
mod tools_v7;

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use crate::domain::sheet::Sheet;
use crate::error::AppResult;
use crate::mcp::json::{extract_object, extract_raw, extract_str, json_escape};
use crate::ops::load_sheet;

/// Stateful spreadsheet session owned by an MCP server process.
#[derive(Debug)]
pub struct McpState {
    pub sheet: Sheet,
    pub(crate) base_dir: Option<PathBuf>,
}

impl McpState {
    pub fn new(sheet: Sheet) -> Self {
        Self {
            sheet,
            base_dir: None,
        }
    }

    /// Construct a session restricting `export_sheet` writes to `base_dir`.
    pub fn with_base_dir(sheet: Sheet, base_dir: PathBuf) -> Self {
        Self {
            sheet,
            base_dir: Some(base_dir),
        }
    }
}

/// Process a single JSON-RPC 2.0 message line and return an optional JSON reply.
pub fn handle_message(state: &mut McpState, line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let id = extract_raw(trimmed, "id");
    let method = extract_str(trimmed, "method").unwrap_or_default();
    if method.starts_with("notifications/") || id.is_none() {
        return None;
    }
    let id_val = id?;
    let result_json = match method.as_str() {
        "initialize" => format!(
            concat!(
                r#"{{"protocolVersion":"2024-11-05","capabilities":{{"tools":{{}}}},"#,
                r#""serverInfo":{{"name":"rusty-csv","version":"{}"}}}}"#
            ),
            env!("CARGO_PKG_VERSION")
        ),
        "ping" => "{}".to_owned(),
        "tools/list" => tools::tools_list_json().replace('\n', ""),
        "tools/call" => handle_tool_call(state, trimmed),
        other => {
            let msg = json_escape(&format!("method not found: {other}"));
            return Some(format!(
                r#"{{"jsonrpc":"2.0","id":{id_val},"error":{{"code":-32601,"message":"{msg}"}}}}"#
            ));
        }
    };
    Some(format!(
        r#"{{"jsonrpc":"2.0","id":{id_val},"result":{result_json}}}"#
    ))
}

fn handle_tool_call(state: &mut McpState, req: &str) -> String {
    let params = extract_object(req, "params").unwrap_or_default();
    let name = extract_str(&params, "name").unwrap_or_default();
    let args = extract_object(&params, "arguments").unwrap_or_else(|| "{}".to_owned());
    match tools::call_tool(state, &name, &args) {
        Ok(text) => format!(
            r#"{{"content":[{{"type":"text","text":"{}"}}],"isError":false}}"#,
            json_escape(&text)
        ),
        Err(err) => format!(
            r#"{{"content":[{{"type":"text","text":"{}"}}],"isError":true}}"#,
            json_escape(&err.to_string())
        ),
    }
}

/// Run the stdio MCP server loop over `path`.
// ALLOW: MCP stdio transport writes JSON-RPC responses directly to stdout.
#[allow(clippy::print_stdout)]
pub fn run_mcp_stdio(path: &Path) -> AppResult<()> {
    let sheet = load_sheet(path)?;
    let base_dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let mut state = McpState::with_base_dir(sheet, base_dir);
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut line = String::new();
    loop {
        line.clear();
        if stdin.lock().read_line(&mut line)? == 0 {
            break;
        }
        if let Some(reply) = handle_message(&mut state, &line) {
            writeln!(stdout, "{reply}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{McpState, handle_message};
    use crate::domain::sheet::Sheet;
    use crate::error::AppResult;

    #[test]
    fn mcp_initialize_list_eval_set_and_clean() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["item".to_owned(), "qty".to_owned()], vec![]);
        sheet.set_input("A1", "apple")?;
        sheet.set_input("B1", "10")?;
        sheet.set_input("A2", "banana")?;
        sheet.set_input("B2", "20")?;
        let mut state = McpState::new(sheet);

        let init = handle_message(
            &mut state,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        )
        .unwrap_or_default();
        assert!(init.contains("rusty-csv"));

        assert_eq!(
            handle_message(
                &mut state,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            ),
            None
        );

        let list = handle_message(
            &mut state,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        )
        .unwrap_or_default();
        assert!(list.contains("eval_formula"));
        assert!(list.contains("goal_seek"));
        assert!(!list.contains('\n'));

        let eval = handle_message(
            &mut state,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"eval_formula","arguments":{"formula":"=SUM(B1:B2)"}}}"#,
        )
        .unwrap_or_default();
        assert!(eval.contains("\"text\":\"30\""));

        let set = handle_message(
            &mut state,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"set_cell","arguments":{"cell":"C1","value":"=B1*3"}}}"#,
        )
        .unwrap_or_default();
        assert!(set.contains("30"));
        Ok(())
    }

    #[test]
    fn mcp_export_rejects_path_traversal_and_outside_base() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["a".to_owned()], vec![]);
        sheet.set_input("A1", "1")?;
        let base = std::env::temp_dir().join(format!("rusty-csv-mcp-sec-{}", std::process::id()));
        std::fs::create_dir_all(&base)?;
        let _guard = DirGuard(base.clone());
        let mut state = McpState::with_base_dir(sheet, base.clone());

        let trav = handle_message(
            &mut state,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"export_sheet","arguments":{"path":"../escape.csv"}}}"#,
        )
        .unwrap_or_default();
        assert!(trav.contains("\"isError\":true"), "got {trav}");

        let abs = handle_message(
            &mut state,
            r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"export_sheet","arguments":{"path":"/etc/passwd"}}}"#,
        )
        .unwrap_or_default();
        assert!(abs.contains("\"isError\":true"), "got {abs}");

        let ok = handle_message(
            &mut state,
            r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"export_sheet","arguments":{"path":"safe.tsv"}}}"#,
        )
        .unwrap_or_default();
        assert!(ok.contains("\"isError\":false"), "got {ok}");
        assert!(base.join("safe.tsv").exists());
        Ok(())
    }

    struct DirGuard(std::path::PathBuf);

    impl Drop for DirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn mcp_wow_tools_ml_corr_pivot_spark_and_charts() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["region".into(), "qty".into(), "price".into()], vec![]);
        for (i, (r, q, p)) in [
            ("North", "10", "20"),
            ("North", "20", "40"),
            ("South", "30", "60"),
            ("South", "40", "80"),
        ]
        .iter()
        .enumerate()
        {
            sheet.set_input(&format!("A{}", i + 1), r)?;
            sheet.set_input(&format!("B{}", i + 1), q)?;
            sheet.set_input(&format!("C{}", i + 1), p)?;
        }
        let base = std::env::temp_dir().join(format!("rusty-csv-mcp-wow-{}", std::process::id()));
        std::fs::create_dir_all(&base)?;
        let _guard = DirGuard(base.clone());
        let mut st = McpState::with_base_dir(sheet, base.clone());
        assert_wow_analytics(&mut st);
        assert_wow_charts(&mut st, &base);
        Ok(())
    }

    fn call_mcp(s: &mut McpState, name: &str, args: &str) -> String {
        let msg = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{args}}}}}"#
        );
        handle_message(s, &msg).unwrap_or_default()
    }

    fn assert_wow_analytics(st: &mut McpState) {
        assert!(call_mcp(st, "np_corr", r#"{"columns":"qty,price"}"#).contains("1.0000"));
        let ols = call_mcp(
            st,
            "ml_ols",
            r#"{"feature_cols":"qty","target_col":"price"}"#,
        );
        assert!(ols.contains("R2 = 1.000000"));
        let km = call_mcp(
            st,
            "ml_kmeans",
            r#"{"feature_cols":"qty,price","k":2,"device":"cpu"}"#,
        );
        assert!(km.contains("backend=cpu"));
        let pv = call_mcp(
            st,
            "pivot_multi",
            r#"{"group_cols":"region","val_col":"qty","aggs":"sum,median"}"#,
        );
        assert!(pv.contains("median"));
        assert!(call_mcp(st, "sparkline", r#"{"column":"qty"}"#).contains("qty:"));
    }

    fn assert_wow_charts(st: &mut McpState, base: &std::path::Path) {
        let svg = call_mcp(
            st,
            "svg_chart",
            r#"{"kind":"pie","x_col":"region","y_col":"qty"}"#,
        );
        assert!(svg.contains("<svg"));
        let ok = call_mcp(
            st,
            "xlsx_chart",
            r#"{"kind":"bar","cat_col":"region","val_col":"qty","path":"ok.xlsx"}"#,
        );
        assert!(ok.contains("\"isError\":false"));
        assert!(base.join("ok.xlsx").exists());
        let bad = call_mcp(
            st,
            "xlsx_chart",
            r#"{"kind":"bar","cat_col":"region","val_col":"qty","path":"../escape.xlsx"}"#,
        );
        assert!(bad.contains("\"isError\":true"));
    }

    #[test]
    fn mcp_v4_sql_anomaly_forecast_and_pca() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["region".into(), "qty".into(), "price".into()], vec![]);
        for (i, (r, q, p)) in [
            ("North", "10", "20"),
            ("North", "11", "22"),
            ("South", "12", "24"),
            ("South", "13", "26"),
            ("East", "100", "200"),
        ]
        .iter()
        .enumerate()
        {
            sheet.set_input(&format!("A{}", i + 1), r)?;
            sheet.set_input(&format!("B{}", i + 1), q)?;
            sheet.set_input(&format!("C{}", i + 1), p)?;
        }
        let mut st = McpState::new(sheet);
        let sql = call_mcp(
            &mut st,
            "sql_query",
            r#"{"query":"SELECT region, SUM(qty) AS t FROM s GROUP BY region ORDER BY t DESC"}"#,
        );
        assert!(sql.contains("East"));
        assert!(call_mcp(&mut st, "anomaly_detect", r#"{"column":"qty"}"#).contains("row=5"));
        assert!(call_mcp(&mut st, "ts_forecast", r#"{"column":"qty","steps":2}"#).contains("t+1"));
        assert!(call_mcp(&mut st, "ml_pca", r#"{"feature_cols":"qty,price"}"#).contains("PC1:"));
        let ins = call_mcp(
            &mut st,
            "insert_row",
            r#"{"position":"top","copy_from_row":5}"#,
        );
        assert!(ins.contains("Inserted row 1 (total rows: 6)"));
        let del = call_mcp(&mut st, "delete_row", r#"{"position":"top"}"#);
        assert!(del.contains("Deleted row 1 (total rows: 5)"));
        Ok(())
    }

    #[test]
    fn mcp_v5_eda_freq_and_rolling() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["cat".into(), "x".into(), "y".into()], vec![]);
        for (i, (c, x, y)) in [
            ("A", "10", "20"),
            ("A", "20", "40"),
            ("B", "30", "60"),
            ("B", "40", "80"),
        ]
        .iter()
        .enumerate()
        {
            sheet.set_input(&format!("A{}", i + 1), c)?;
            sheet.set_input(&format!("B{}", i + 1), x)?;
            sheet.set_input(&format!("C{}", i + 1), y)?;
        }
        let mut st = McpState::new(sheet);
        assert!(call_mcp(&mut st, "auto_eda", "{}").contains("Auto-EDA Report:"));
        assert!(call_mcp(&mut st, "value_counts", r#"{"column":"cat"}"#).contains("50.00%"));
        assert!(
            call_mcp(
                &mut st,
                "rolling_stats",
                r#"{"column":"x","window":2,"op":"mean"}"#
            )
            .contains("15.0")
        );
        Ok(())
    }

    #[test]
    fn mcp_v6_braille_plot_and_automl() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["x".into(), "y".into()], vec![]);
        for i in 0..30_usize {
            let fi = f64::from(u32::try_from(i).unwrap_or(0));
            sheet.set_input(&format!("A{}", i + 1), &format!("{fi:.1}"))?;
            sheet.set_input(&format!("B{}", i + 1), &format!("{:.1}", fi * fi))?;
        }
        let mut st = McpState::new(sheet);
        assert!(
            call_mcp(&mut st, "braille_plot", r#"{"kind":"line","x_col":"x"}"#).contains("n=30")
        );
        assert!(
            call_mcp(
                &mut st,
                "braille_plot",
                r#"{"kind":"scatter","x_col":"x","y_col":"y"}"#
            )
            .contains("R²=")
        );
        let aml = call_mcp(&mut st, "ml_automl", r#"{"target_col":"y"}"#);
        assert!(aml.contains("AutoML Leaderboard") && aml.contains("GBDT"));
        Ok(())
    }

    #[test]
    fn mcp_v7_fuzzy_dedup_join_and_diff() -> AppResult<()> {
        let mut sheet = Sheet::new(vec!["name".into(), "val".into()], vec![]);
        for (i, (n, v)) in [
            ("Microsoft", "10"),
            ("Microsfot", "20"),
            ("Apple Inc", "30"),
        ]
        .iter()
        .enumerate()
        {
            sheet.set_input(&format!("A{}", i + 1), n)?;
            sheet.set_input(&format!("B{}", i + 1), v)?;
        }
        let base = std::env::temp_dir().join(format!("rusty-csv-mcp-v7-{}", std::process::id()));
        std::fs::create_dir_all(&base)?;
        let _guard = DirGuard(base.clone());
        std::fs::write(base.join("tiers.csv"), "company,tier\nMicrosof,gold\n")?;
        std::fs::write(
            base.join("old.csv"),
            "name,val\nMicrosoft,10\nMicrosfot,20\nApple Inc,99\n",
        )?;
        let mut st = McpState::with_base_dir(sheet, base);
        let dedup = call_mcp(
            &mut st,
            "fuzzy_dedup",
            r#"{"column":"name","threshold":0.85}"#,
        );
        assert!(dedup.contains("duplicates_removed=1"), "got {dedup}");
        let join = call_mcp(
            &mut st,
            "fuzzy_join",
            r#"{"right_path":"tiers.csv","left_col":"name","right_col":"company","threshold":0.82}"#,
        );
        assert!(
            join.contains("gold") && join.contains("_fuzzy_score"),
            "got {join}"
        );
        let bad = call_mcp(
            &mut st,
            "fuzzy_join",
            r#"{"right_path":"../escape.csv","left_col":"name","right_col":"company"}"#,
        );
        assert!(bad.contains("\"isError\":true"), "got {bad}");
        let diff = call_mcp(&mut st, "sheet_diff", r#"{"other_path":"old.csv"}"#);
        assert!(diff.contains("'99' -> '30'"), "got {diff}");
        let bad_diff = call_mcp(&mut st, "sheet_diff", r#"{"other_path":"../escape.csv"}"#);
        assert!(bad_diff.contains("\"isError\":true"), "got {bad_diff}");
        Ok(())
    }

    #[test]
    fn mcp_v8_paged_read_and_path_guard() -> AppResult<()> {
        let base = std::env::temp_dir().join(format!("rusty-csv-mcp-v8-{}", std::process::id()));
        std::fs::create_dir_all(&base)?;
        let _guard = DirGuard(base.clone());
        let mut csv = String::from("id,name\n");
        for i in 1..=2_500_usize {
            use std::fmt::Write as _;
            let _ = writeln!(csv, "{i},row{i}");
        }
        std::fs::write(base.join("huge.csv"), csv)?;
        let mut st = McpState::with_base_dir(Sheet::new(vec!["a".into()], vec![]), base);
        let ok = call_mcp(
            &mut st,
            "paged_read",
            r#"{"path":"huge.csv","offset":2000,"limit":3}"#,
        );
        assert!(
            ok.contains("rows 2000..2003 of 2500") && ok.contains("row2001"),
            "got {ok}"
        );
        let bad = call_mcp(
            &mut st,
            "paged_read",
            r#"{"path":"../escape.csv","offset":0,"limit":3}"#,
        );
        assert!(bad.contains("\"isError\":true"), "got {bad}");
        Ok(())
    }

    #[test]
    fn mcp_v9_solver_and_data_table() -> AppResult<()> {
        let mut s = Sheet::new(
            vec![
                "x".into(),
                "y".into(),
                "obj".into(),
                "c1".into(),
                "c2".into(),
            ],
            vec![],
        );
        s.set_input("A1", "0")?;
        s.set_input("B1", "0")?;
        s.set_input("C1", "=3*A1+5*B1")?;
        s.set_input("D1", "=A1+2*B1")?;
        s.set_input("E1", "=2*A1+B1")?;
        let mut st = McpState::new(s);
        let sol = call_mcp(
            &mut st,
            "solve_model",
            r#"{"objective_cell":"C1","goal":"max","var_cells":"A1,B1","constraints":"D1<=10;E1<=8;A1>=0;B1>=0"}"#,
        );
        assert!(
            sol.contains("feasible=true") && sol.contains("objective=26"),
            "got {sol}"
        );
        let dt = call_mcp(
            &mut st,
            "data_table",
            r#"{"formula_cell":"C1","row_cell":"A1","row_values":"1,2","col_cell":"B1","col_values":"1,2"}"#,
        );
        assert!(dt.contains("16"), "got {dt}");
        Ok(())
    }

    #[test]
    fn mcp_v10_xlsx_rich_meta_and_guard() -> AppResult<()> {
        let mut s = Sheet::new(vec!["item".into(), "price".into()], vec![]);
        s.set_input("A1", "Book")?;
        s.set_input("B1", "25")?;
        let base = std::env::temp_dir().join(format!("rusty-csv-mcp-v10-{}", std::process::id()));
        std::fs::create_dir_all(&base)?;
        let _guard = DirGuard(base.clone());
        let mut st = McpState::with_base_dir(s, base);
        let exp = call_mcp(
            &mut st,
            "xlsx_export_rich",
            r#"{"path":"rich.xlsx","named_ranges":"UNIT=B2","merges":"A1:B1","comments":"B2:Check"}"#,
        );
        assert!(exp.contains("\"isError\":false"), "got {exp}");
        let meta = call_mcp(&mut st, "xlsx_inspect_meta", r#"{"path":"rich.xlsx"}"#);
        assert!(
            meta.contains("UNIT") && meta.contains("A1:B1") && meta.contains("Check"),
            "got {meta}"
        );
        let bad = call_mcp(&mut st, "xlsx_export_rich", r#"{"path":"../escape.xlsx"}"#);
        assert!(bad.contains("\"isError\":true"), "got {bad}");
        Ok(())
    }

    #[test]
    fn mcp_v11_parquet_export_and_info() -> AppResult<()> {
        let mut s = Sheet::new(vec!["region".into(), "qty".into()], vec![]);
        s.set_input("A1", "North")?;
        s.set_input("B1", "12")?;
        s.set_input("A2", "South")?;
        s.set_input("B2", "24")?;
        let base = std::env::temp_dir().join(format!("rusty-csv-mcp-v11-{}", std::process::id()));
        std::fs::create_dir_all(&base)?;
        let _guard = DirGuard(base.clone());
        let mut st = McpState::with_base_dir(s, base.clone());
        let exp = call_mcp(&mut st, "export_sheet", r#"{"path":"data.parquet"}"#);
        assert!(exp.contains("\"isError\":false"), "got {exp}");
        let info = call_mcp(&mut st, "parquet_info", r#"{"path":"data.parquet"}"#);
        assert!(
            info.contains("rows=2") && info.contains("GZIP"),
            "got {info}"
        );
        let back = crate::storage::parquet_read::read_parquet(base.join("data.parquet"))?;
        assert_eq!(back.nrows(), 2);
        let bad = call_mcp(&mut st, "parquet_info", r#"{"path":"../escape.parquet"}"#);
        assert!(bad.contains("\"isError\":true"), "got {bad}");
        Ok(())
    }
}
