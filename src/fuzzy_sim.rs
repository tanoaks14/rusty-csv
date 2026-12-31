//! Case-insensitive string similarity metrics for fuzzy matching.

/// Compute case-insensitive Jaro-Winkler similarity in `[0.0, 1.0]`.
pub fn jaro_winkler(lhs: &str, rhs: &str) -> f64 {
    let lhs_chars: Vec<char> = lhs.chars().flat_map(char::to_lowercase).collect();
    let rhs_chars: Vec<char> = rhs.chars().flat_map(char::to_lowercase).collect();
    if lhs_chars.is_empty() && rhs_chars.is_empty() {
        return 1.0;
    }
    if lhs_chars.is_empty() || rhs_chars.is_empty() {
        return 0.0;
    }
    if lhs_chars == rhs_chars {
        return 1.0;
    }
    let jaro = jaro_core(&lhs_chars, &rhs_chars);
    let prefix = lhs_chars
        .iter()
        .zip(&rhs_chars)
        .take(4)
        .take_while(|(left, right)| left == right)
        .count();
    let bonus = 0.1 * usize_to_f64(prefix) * (1.0 - jaro);
    (jaro + bonus).clamp(0.0, 1.0)
}

fn jaro_core(lhs: &[char], rhs: &[char]) -> f64 {
    let max_len = lhs.len().max(rhs.len());
    let window = (max_len / 2).saturating_sub(1);
    let mut lhs_matched = vec![false; lhs.len()];
    let mut rhs_matched = vec![false; rhs.len()];
    let mut matches = 0_usize;
    for (idx, &ch) in lhs.iter().enumerate() {
        let start = idx.saturating_sub(window);
        let end = (idx + window + 1).min(rhs.len());
        for jdx in start..end {
            if !rhs_matched[jdx] && ch == rhs[jdx] {
                lhs_matched[idx] = true;
                rhs_matched[jdx] = true;
                matches += 1;
                break;
            }
        }
    }
    if matches == 0 {
        return 0.0;
    }
    let mut half_trans = 0_usize;
    let mut rhs_pos = 0_usize;
    for (idx, &matched) in lhs_matched.iter().enumerate() {
        if !matched {
            continue;
        }
        while !rhs_matched[rhs_pos] {
            rhs_pos += 1;
        }
        if lhs[idx] != rhs[rhs_pos] {
            half_trans += 1;
        }
        rhs_pos += 1;
    }
    let matches_f = usize_to_f64(matches);
    let trans_f = usize_to_f64(half_trans) / 2.0;
    (matches_f / usize_to_f64(lhs.len())
        + matches_f / usize_to_f64(rhs.len())
        + (matches_f - trans_f) / matches_f)
        / 3.0
}

/// Compute case-insensitive Levenshtein similarity ratio in `[0.0, 1.0]`.
pub fn levenshtein_ratio(lhs: &str, rhs: &str) -> f64 {
    let lhs_chars: Vec<char> = lhs.chars().flat_map(char::to_lowercase).collect();
    let rhs_chars: Vec<char> = rhs.chars().flat_map(char::to_lowercase).collect();
    let max_len = lhs_chars.len().max(rhs_chars.len());
    if max_len == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=rhs_chars.len()).collect();
    let mut curr = vec![0_usize; rhs_chars.len() + 1];
    for (idx, &ch_l) in lhs_chars.iter().enumerate() {
        curr[0] = idx + 1;
        for (jdx, &ch_r) in rhs_chars.iter().enumerate() {
            let cost = usize::from(ch_l != ch_r);
            curr[jdx + 1] = (prev[jdx + 1] + 1).min(curr[jdx] + 1).min(prev[jdx] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let dist = prev[rhs_chars.len()];
    (1.0 - usize_to_f64(dist) / usize_to_f64(max_len)).clamp(0.0, 1.0)
}

fn usize_to_f64(val: usize) -> f64 {
    f64::from(u32::try_from(val).unwrap_or(u32::MAX))
}
