//! Keeps `src/generated/bindings.ts` in sync with the Rust DTOs.

use std::path::PathBuf;

fn target() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/generated/bindings.ts")
}

#[test]
fn generated_types_are_current() {
    let want = bystro_desktop::ts_export::bindings();
    let path = target();
    if std::env::var_os("UPDATE_TS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(
        have, want,
        "src/generated/bindings.ts is stale: run `cd src-tauri && UPDATE_TS=1 cargo test --test ts_types` and commit it"
    );
}
