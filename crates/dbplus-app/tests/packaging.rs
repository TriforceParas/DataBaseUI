//! The installers must keep the identity of the Tauri app they replace, or upgrades land in a
//! second install with an empty data folder.

const PACKAGER: &str = include_str!("../packaging/packager.toml.in");

#[test]
fn installers_use_the_app_identifier_and_name() {
    let identifier = dbplus_core::paths::APP_IDENTIFIER;
    assert!(PACKAGER.contains(&format!("identifier = \"{identifier}\"")));
    assert!(PACKAGER.contains("product-name = \"DB+ SQL Manager\""));
    assert_eq!(identifier, "com.dbplus.sqlmanager");
}
