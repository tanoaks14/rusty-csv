//! Context-aware autocomplete for TUI `:` commands, column names, and options.

use crate::domain::address::index_to_col;

/// Command metadata: `(name, usage, arg_kind_slots)`.
const COMMANDS: &[(&str, &str, &[Slot])] = &[
    ("w", ":w [path]", &[]),
    ("wq", ":wq [path]", &[]),
    ("save", ":save [path]", &[]),
    ("q", ":q", &[]),
    ("q!", ":q!", &[]),
    ("goto", ":goto <row|A1>", &[]),
    ("sort", ":sort <col> [asc|desc]", &[Slot::Col, Slot::Dir]),
    (
        "multisort",
        ":multisort <c1> <asc|desc> <c2> <asc|desc>",
        &[Slot::Col, Slot::Dir, Slot::Col, Slot::Dir],
    ),
    (
        "filter",
        ":filter <col> <op> <value>",
        &[Slot::Col, Slot::Op],
    ),
    ("unfilter", ":unfilter", &[]),
    ("eval", ":eval <formula>", &[]),
    ("filldown", ":filldown [count]", &[]),
    ("replace", ":replace <find> <new>", &[]),
    (
        "fmt",
        ":fmt <col> <currency|percent|fixed2|thousands|inr|euro|general>",
        &[Slot::Col, Slot::Fmt],
    ),
    ("width", ":width <col> <4..48>", &[Slot::Col]),
    ("freeze", ":freeze <ncols>", &[]),
    (
        "pivot",
        ":pivot <group_col> <val_col>",
        &[Slot::Col, Slot::Col],
    ),
    (
        "crosstab",
        ":crosstab <row_col> <col_col> <val_col> [sum|avg|count]",
        &[Slot::Col, Slot::Col, Slot::Col],
    ),
    (
        "chart",
        ":chart <label_col> <val_col>",
        &[Slot::Col, Slot::Col],
    ),
    (
        "svgchart",
        ":svgchart <bar|line|pie> <x_col> <y_col> <file.svg>",
        &[Slot::Any, Slot::Col, Slot::Col],
    ),
    (
        "xlsxchart",
        ":xlsxchart <col|bar|line|pie> <cat_col> <val_col> <file.xlsx>",
        &[Slot::XlsxKind, Slot::Col, Slot::Col],
    ),
    ("spark", ":spark <col>", &[Slot::Col]),
    ("dedup", ":dedup [col]", &[Slot::Col]),
    ("splitcol", ":splitcol <col> <delim>", &[Slot::Col]),
    (
        "validate",
        ":validate <col> <nonempty|range|minlen>",
        &[Slot::Col, Slot::Rule],
    ),
    (
        "cf",
        ":cf <col> <gt|lt|contains> <val> <green|red|yellow|blue>",
        &[Slot::Col, Slot::CfOp, Slot::Any, Slot::Color],
    ),
    ("quality", ":quality", &[]),
    ("stats", ":stats", &[]),
    ("diagnose", ":diagnose", &[]),
    ("clean", ":clean", &[]),
    ("explain", ":explain", &[]),
    ("ask", ":ask <question>", &[]),
    (
        "goalseek",
        ":goalseek <in_cell> <formula_cell> <target>",
        &[],
    ),
    ("addrow", ":addrow", &[]),
    ("addcol", ":addcol [name]", &[]),
    ("newtab", ":newtab <name>", &[]),
    ("sheet", ":sheet <name|idx>", &[]),
    ("renametab", ":renametab <name>", &[]),
    ("deltab", ":deltab", &[]),
    ("recipe", ":recipe [path]", &[]),
    ("sql", ":sql <SELECT ...>", &[]),
    ("anomaly", ":anomaly <col> [threshold]", &[Slot::Col]),
    ("forecast", ":forecast <col> [steps]", &[Slot::Col]),
    ("pca", ":pca <c1,c2,...> [k]", &[Slot::Col]),
    ("hist", ":hist <col> [bins]", &[Slot::Col]),
    (
        "insertrow",
        ":insertrow [top|mid|bottom|row]",
        &[Slot::RowPos],
    ),
    ("delrow", ":delrow [top|mid|bottom|row]", &[Slot::RowPos]),
    ("duprow", ":duprow", &[]),
    (
        "insertpaste",
        ":insertpaste [top|mid|bottom|row]",
        &[Slot::RowPos],
    ),
    ("autofit", ":autofit [col|all]", &[Slot::Col]),
    ("eda", ":eda", &[]),
    ("freq", ":freq <col> [top]", &[Slot::Col]),
    ("rolling", ":rolling <col> <win> [op]", &[Slot::Col]),
    ("insertcol", ":insertcol [name]", &[]),
    ("delcol", ":delcol [col]", &[Slot::Col]),
    ("renamecol", ":renamecol <old> <new>", &[Slot::Col]),
    (
        "plot",
        ":plot <line|scatter|box|bar> <col1> [col2]",
        &[Slot::PlotKind, Slot::Col, Slot::Col],
    ),
    ("automl", ":automl <target_col> [f1,f2,...]", &[Slot::Col]),
    ("fuzzydedup", ":fuzzydedup <col> [threshold]", &[Slot::Col]),
    (
        "fuzzyjoin",
        ":fuzzyjoin <file> <l_col> <r_col> [thr]",
        &[Slot::Any, Slot::Col],
    ),
    ("snapshot", ":snapshot", &[]),
    ("diffsnap", ":diffsnap", &[]),
    ("difffile", ":difffile <other_file>", &[]),
    ("page", ":page <row> [count]", &[]),
    ("help", ":help", &[]),
];

#[derive(Clone, Copy)]
enum Slot {
    Col,
    Dir,
    Op,
    Fmt,
    Rule,
    CfOp,
    Color,
    XlsxKind,
    RowPos,
    PlotKind,
    Any,
}

/// Live completion hints and inline usage syntax for the current `:` buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CommandHints {
    pub(crate) usage: Option<&'static str>,
    pub(crate) items: Vec<String>,
}

/// Compute usage syntax and candidate completions for `input` (without leading `:`).
pub(crate) fn command_hints(input: &str, headers: &[String]) -> CommandHints {
    let trailing_space = input.ends_with(' ');
    let tokens: Vec<&str> = input.split_whitespace().collect();
    if tokens.is_empty() {
        return CommandHints {
            usage: Some("Type command name + Tab to complete"),
            items: COMMANDS.iter().take(10).map(|c| c.0.to_owned()).collect(),
        };
    }
    let cmd_token = tokens[0].to_ascii_lowercase();
    if tokens.len() == 1 && !trailing_space {
        let items: Vec<String> = COMMANDS
            .iter()
            .filter(|(name, _, _)| name.starts_with(&cmd_token))
            .map(|(name, _, _)| (*name).to_owned())
            .take(8)
            .collect();
        let usage = COMMANDS
            .iter()
            .find(|(name, _, _)| *name == cmd_token)
            .map(|(_, u, _)| *u);
        return CommandHints { usage, items };
    }
    let Some((_, usage, slots)) = COMMANDS.iter().find(|(name, _, _)| *name == cmd_token) else {
        return CommandHints::default();
    };
    let arg_idx = if trailing_space {
        tokens.len().saturating_sub(1)
    } else {
        tokens.len().saturating_sub(2)
    };
    let prefix = if trailing_space {
        ""
    } else {
        tokens.last().copied().unwrap_or("")
    };
    let items = slots
        .get(arg_idx)
        .map_or_else(Vec::new, |&slot| slot_candidates(slot, prefix, headers));
    CommandHints {
        usage: Some(*usage),
        items,
    }
}

/// Apply `Tab` completion to the trailing token of `input`. Returns `None` if
/// no candidate matches.
pub(crate) fn complete_command(input: &str, headers: &[String]) -> Option<String> {
    let hints = command_hints(input, headers);
    let first = hints.items.first()?;
    let trailing_space = input.ends_with(' ');
    if trailing_space {
        return Some(format!("{input}{first} "));
    }
    let prefix_end = input.rfind(char::is_whitespace).map_or(0, |i| i + 1);
    Some(format!("{}{first} ", &input[..prefix_end]))
}

/// Apply `Tab` completion when editing a formula (`=`), returning the updated buffer.
pub(crate) fn complete_formula_input(input: &str, headers: &[String]) -> Option<String> {
    if !input.starts_with('=') {
        return None;
    }
    let first = crate::formula::suggest_completions(input, headers)
        .into_iter()
        .next()?;
    let start = input
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    Some(format!("{}{first}", &input[..start]))
}

fn slot_candidates(slot: Slot, prefix: &str, headers: &[String]) -> Vec<String> {
    let low = prefix.to_ascii_lowercase();
    match slot {
        Slot::Col => headers
            .iter()
            .enumerate()
            .filter(|(i, h)| {
                h.to_ascii_lowercase().starts_with(&low)
                    || index_to_col(*i).to_ascii_lowercase().starts_with(&low)
            })
            .map(|(_, h)| h.clone())
            .take(8)
            .collect(),
        Slot::Dir => filter_static(&["asc", "desc"], &low),
        Slot::Op => filter_static(&["=", "!=", ">", ">=", "<", "<=", "contains"], &low),
        Slot::Fmt => filter_static(
            &[
                "currency",
                "percent",
                "fixed2",
                "thousands",
                "inr",
                "euro",
                "general",
            ],
            &low,
        ),
        Slot::Rule => filter_static(&["nonempty", "range", "minlen"], &low),
        Slot::CfOp => filter_static(&["gt", "lt", "contains"], &low),
        Slot::Color => filter_static(&["green", "red", "yellow", "blue"], &low),
        Slot::XlsxKind => filter_static(&["col", "bar", "line", "pie"], &low),
        Slot::RowPos => filter_static(&["top", "mid", "bottom"], &low),
        Slot::PlotKind => filter_static(&["line", "scatter", "box", "bar"], &low),
        Slot::Any => Vec::new(),
    }
}

fn filter_static(choices: &[&str], prefix_lower: &str) -> Vec<String> {
    choices
        .iter()
        .filter(|s| s.starts_with(prefix_lower))
        .map(|&s| s.to_owned())
        .collect()
}

/// Format compact column-letter labels like `qty(D)` for display in the hint strip.
pub(crate) fn format_col_hint(headers: &[String], cmd_input: &str) -> Vec<String> {
    let hints = command_hints(cmd_input, headers);
    hints
        .items
        .into_iter()
        .map(|item| {
            if let Some(idx) = headers.iter().position(|h| h == &item) {
                format!("{item}({})", index_to_col(idx))
            } else {
                item
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{command_hints, complete_command, format_col_hint};

    #[test]
    fn completes_commands_columns_and_keywords() {
        let headers = vec!["sku".to_owned(), "region".to_owned(), "qty".to_owned()];
        let h1 = command_hints("fi", &headers);
        assert!(h1.items.contains(&"filter".to_owned()));
        assert_eq!(complete_command("fi", &headers), Some("filter ".to_owned()));

        let h2 = command_hints("fmt ", &headers);
        assert_eq!(h2.items, vec!["sku", "region", "qty"]);
        assert!(format_col_hint(&headers, "fmt ").contains(&"qty(C)".to_owned()));

        assert_eq!(
            complete_command("fmt q", &headers),
            Some("fmt qty ".to_owned())
        );
        let h3 = command_hints("fmt qty c", &headers);
        assert_eq!(h3.items, vec!["currency"]);
    }
}
