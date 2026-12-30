use crate::error::{AppError, AppResult};

/// Pure domain logic — zero I/O or framework imports allowed in `domain/`.
///
/// ```
/// assert_eq!(greet_example(), "hello");
/// fn greet_example() -> &'static str { "hello" }
/// ```
pub fn greet(name: &str) -> AppResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("name must not be empty".to_owned()));
    }
    Ok(format!("hello, {trimmed}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greets_trimmed_name() {
        assert_eq!(greet("  rust  ").ok().as_deref(), Some("hello, rust"));
    }

    #[test]
    fn rejects_empty_name() {
        assert!(matches!(greet(""), Err(AppError::InvalidInput(_))));
    }
}
