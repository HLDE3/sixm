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

/// Optional stock tools are left on disk and on the server. Their client
/// scripts/pages are not started, so hidden menus cannot capture input.
pub fn resource_enabled(name: &str) -> bool {
    stock_menus() || !stock_menu_resource(name)
}

fn stock_menus() -> bool {
    static STOCK_MENUS: LazyLock<bool> =
        LazyLock::new(|| enabled(std::env::var("SIXM_STOCK_MENUS").ok().as_deref()));
    *STOCK_MENUS
}

pub fn resource_page_enabled(name: &str) -> bool {
    stock_menus() || name != "voice"
}

fn stock_menu_resource(name: &str) -> bool {
    matches!(name, "peds" | "roster" | "race" | "weapons"
        | "moderation" | "car-tools" | "god" | "waypoint")
}

#[test]
fn stock_menu_filter_keeps_chat_auth_and_gameplay_resources() {
    for name in ["chat", "slop-core", "voice", "save", "traffic", "playerblips", "custom-menu"] {
        assert!(!stock_menu_resource(name), "{name} must remain available");
    }
    for name in ["peds", "roster", "race", "weapons", "moderation", "car-tools", "god", "waypoint"] {
        assert!(stock_menu_resource(name), "{name} supplies stock menu tools");
    }
}

#[test]
fn presentation_defaults_on_and_requires_explicit_zero() {
    for value in [None, Some(""), Some("1"), Some("false")] {
        assert!(enabled(value));
    }
    assert!(!enabled(Some("0")));
}
