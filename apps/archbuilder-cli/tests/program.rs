//! What the programs say about themselves: `--version` and the Windows file properties.

#![allow(clippy::unwrap_used, reason = "test code")]

include!("../../../packaging/windows/resource.rs");

#[test]
fn version_is_the_one_of_the_workspace() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_archbuilder-cli"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        concat!("archbuilder-cli ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn the_resource_file_has_the_icon_and_the_properties() {
    let ico = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packaging/windows/archbuilder.ico"
    ))
    .unwrap();
    let res = resources("0.2.0", &[("ProductName", "ArchBuilder")], &ico).unwrap();
    assert_eq!(res.len() % 4, 0);
    assert!(
        res.windows(22)
            .any(|w| w == utf16("ArchBuilder")[..22].as_ref())
    );
    // A truncated icon file is refused, not read past its end.
    assert!(resources("0.2.0", &[], &ico[..40]).is_none());
}
