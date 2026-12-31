//! Best-effort OS clipboard helper (Wayland `wl-copy`, X11 `xclip`, macOS `pbcopy`)
//! and compact header column-type badges.

use crate::domain::formula::Value;
use crate::domain::sheet::CellEntry;
use crate::formula::format_value;
use crate::tui::selection::ClipboardRange;
use crate::tui::state::TuiApp;

/// Return a compact column-type glyph inferred from the first non-empty cached value.
pub(crate) fn col_type_badge(app: &TuiApp, col: usize) -> &'static str {
    for row in &app.eval_cache {
        match row.get(col) {
            Some(Value::Number(_)) => return " #",
            Some(Value::Text(s)) if !s.is_empty() => return " a",
            Some(Value::Bool(_)) => return " ?",
            Some(Value::Date(_)) => return " d",
            _ => {}
        }
    }
    ""
}

/// Format a [`ClipboardRange`] as tab-separated text suitable for OS paste.
pub(crate) fn format_tsv(clip: &ClipboardRange) -> String {
    let mut out = String::new();
    for (r, row) in clip.entries.iter().enumerate() {
        if r > 0 {
            out.push('\n');
        }
        for (c, entry) in row.iter().enumerate() {
            if c > 0 {
                out.push('\t');
            }
            match entry {
                CellEntry::Value(v) => out.push_str(&format_value(v)),
                CellEntry::Formula(f) => out.push_str(f),
                CellEntry::Empty => {}
            }
        }
    }
    out
}

/// Push `text` to the system clipboard if a standard clipboard tool is installed.
#[cfg(not(test))]
pub(crate) fn os_copy(text: &str) {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let candidates: &[(&str, &[&str])] = &[
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("pbcopy", &[]),
    ];
    for &(bin, args) in candidates {
        if let Ok(mut child) = Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
            return;
        }
    }
}

#[cfg(test)]
pub(crate) fn os_copy(_text: &str) {}

/// Read plain text from the system clipboard if a standard tool is installed.
#[cfg(not(test))]
pub(crate) fn os_paste() -> Option<String> {
    use std::process::Command;

    let candidates: &[(&str, &[&str])] = &[
        ("wl-paste", &["-n"]),
        ("xclip", &["-o", "-selection", "clipboard"]),
        ("pbpaste", &[]),
    ];
    for &(bin, args) in candidates {
        if let Ok(output) = Command::new(bin).args(args).output()
            && output.status.success()
            && let Ok(text) = String::from_utf8(output.stdout)
            && !text.is_empty()
        {
            return Some(text);
        }
    }
    None
}

#[cfg(test)]
pub(crate) fn os_paste() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::format_tsv;
    use crate::domain::formula::Value;
    use crate::domain::sheet::CellEntry;
    use crate::tui::selection::ClipboardRange;

    #[test]
    fn formats_clipboard_range_as_tsv() {
        let clip = ClipboardRange {
            origin: (0, 0),
            entries: vec![
                vec![
                    CellEntry::Value(Value::Text("a".into())),
                    CellEntry::Value(Value::Number(1.0)),
                ],
                vec![CellEntry::Formula("=A1".into()), CellEntry::Empty],
            ],
        };
        assert_eq!(format_tsv(&clip), "a\t1\n=A1\t");
    }
}
