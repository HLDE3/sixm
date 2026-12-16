//! Optional built-in presentation for clients supplying their own NUI.
//! Read once per DLL load; changing either setting requires a restart/reload.
use std::sync::LazyLock;

fn enabled(value: Option<&str>) -> bool {
    value != Some("0")
}

pub fn menu() -> bool {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| enabled(std::env::var("SIXM_BUILTIN_MENU").ok().as_deref()));
    *ENABLED
}

pub fn notifications() -> bool {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| enabled(std::env::var("SIXM_NOTIFICATIONS").ok().as_deref()));
    *ENABLED
}

#[test]
fn presentation_defaults_on_and_requires_explicit_zero() {
    for value in [None, Some(""), Some("1"), Some("false")] {
        assert!(enabled(value));
    }
    assert!(!enabled(Some("0")));
}
