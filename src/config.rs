use crate::error::{AppError, AppResult};

/// Validated runtime configuration. Keep small; nest sub-structs past 8 fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub app_name: String,
}

impl Config {
    pub fn from_env() -> AppResult<Self> {
        let app_name = std::env::var("APP_NAME").unwrap_or_else(|_| "app".to_owned());
        Self::new(app_name)
    }

    pub fn new(app_name: String) -> AppResult<Self> {
        if app_name.trim().is_empty() {
            return Err(AppError::Config("APP_NAME must not be empty".to_owned()));
        }
        Ok(Self { app_name })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_blank_app_name() {
        assert!(matches!(
            Config::new("   ".to_owned()),
            Err(AppError::Config(_))
        ));
    }

    #[test]
    fn accepts_valid_app_name() {
        assert_eq!(
            Config::new("demo".to_owned()).ok().map(|c| c.app_name),
            Some("demo".to_owned())
        );
    }
}
