use rusty_csv::{AppError, Config, domain};

#[test]
fn end_to_end_greeting() {
    let cfg = Config::new("world".to_owned()).ok();
    assert!(cfg.is_some());
    if let Some(c) = cfg {
        assert_eq!(
            domain::greet(&c.app_name).ok().as_deref(),
            Some("hello, world")
        );
    }
}

#[test]
fn invalid_input_returns_typed_error() {
    assert!(matches!(
        domain::greet("  "),
        Err(AppError::InvalidInput(_))
    ));
}
