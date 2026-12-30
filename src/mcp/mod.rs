//! Zero-dependency stdio JSON-RPC 2.0 MCP server for agent-driven spreadsheets.
//!
//! Launch via `rusty-csv mcp <file.csv|file.rcf>`. Exposes 13 tools covering
//! inspection, formula evaluation, edits, fill-down, sorting, filtering,
//! pivot tables, data quality, AI cleaning proposals, debugging, Goal Seek,
//! and multi-format export (`.csv`/`.rcf`/`.xlsx`/`.json`/`.tsv`/`.html`).

mod json;
mod tools;

use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::domain::sheet::Sheet;
use crate::error::AppResult;
use crate::mcp::json::{extract_object, extract_raw, extract_str, json_escape};
use crate::ops::load_sheet;

/// Stateful spreadsheet session owned by an MCP server process.
#[derive(Debug)]
pub struct McpState {
    pub sheet: Sheet,
}

impl McpState {
    pub fn new(sheet: Sheet) -> Self {
        Self { sheet }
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
        "initialize" => concat!(
            r#"{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"#,
            r#""serverInfo":{"name":"rusty-csv","version":"0.1.0"}}"#
        )
        .to_owned(),
        "ping" => "{}".to_owned(),
        "tools/list" => tools::tools_list_json().to_owned(),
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
    let mut state = McpState::new(sheet);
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
}
