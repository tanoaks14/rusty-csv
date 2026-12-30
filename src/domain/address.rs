//! A1-style column letter conversions (pure, no I/O).

/// Convert A1 column letters (case-insensitive) to a 0-based column index.
///
/// `"A"` -> `0`, `"Z"` -> `25`, `"AA"` -> `26`, `"BC"` -> `54`.
pub fn col_to_index(letters: &str) -> Option<usize> {
    if letters.is_empty() {
        return None;
    }
    let mut index: usize = 0;
    for byte in letters.bytes() {
        if !byte.is_ascii_alphabetic() {
            return None;
        }
        let upper = byte.to_ascii_uppercase();
        let digit = usize::from(upper - b'A') + 1;
        index = index.checked_mul(26)?.checked_add(digit)?;
    }
    index.checked_sub(1)
}

/// Convert a 0-based column index to uppercase A1 column letters.
///
/// `0` -> `"A"`, `25` -> `"Z"`, `26` -> `"AA"`, `54` -> `"BC"`.
pub fn index_to_col(mut index: usize) -> String {
    let mut letters = Vec::new();
    loop {
        let rem = u8::try_from(index % 26).unwrap_or(0);
        letters.push((b'A' + rem) as char);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    letters.iter().rev().collect()
}

/// Format 0-based `(col, row)` coordinates as an A1 cell reference.
pub fn format_cell_ref(col: usize, row: usize) -> String {
    format!("{}{}", index_to_col(col), row.saturating_add(1))
}

#[cfg(test)]
mod tests {
    use super::{col_to_index, format_cell_ref, index_to_col};

    #[test]
    fn round_trips_column_indices() {
        for idx in [0, 1, 25, 26, 27, 51, 52, 54, 701, 702] {
            let label = index_to_col(idx);
            assert_eq!(col_to_index(&label), Some(idx));
        }
    }

    #[test]
    fn col_to_index_is_case_insensitive_and_validates() {
        assert_eq!(col_to_index("a"), Some(0));
        assert_eq!(col_to_index("bc"), Some(54));
        assert_eq!(col_to_index(""), None);
        assert_eq!(col_to_index("A1"), None);
    }

    #[test]
    fn formats_a1_reference() {
        assert_eq!(format_cell_ref(0, 0), "A1");
        assert_eq!(format_cell_ref(26, 9), "AA10");
    }
}
