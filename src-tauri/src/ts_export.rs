//! TypeScript declarations for the DTOs the UI receives, generated with `ts-rs`.
//! `src/generated/bindings.ts` is committed; the `generated_types_are_current` test fails
//! when it is stale. Regenerate with `UPDATE_TS=1 cargo test --test ts_types`.

use crate::dto::{AppSettings, DownloadDto, SegmentDto, StateDto};
use crate::meta::Meta;
use crate::rpc_daemon::DaemonStatusSnapshot;
use ts_rs::TS;

pub const HEADER: &str = "// GENERATED from the Rust DTOs by ts-rs (src-tauri/src/ts_export.rs). Do not edit.\n// Regenerate: cd src-tauri && UPDATE_TS=1 cargo test --test ts_types\n\n";

/// Full contents of the generated bindings file.
pub fn bindings() -> String {
    let decls = [
        SegmentDto::decl(),
        DownloadDto::decl(),
        AppSettings::decl(),
        StateDto::decl(),
        Meta::decl(),
        DaemonStatusSnapshot::decl(),
    ];
    let mut out = HEADER.to_string();
    for d in decls {
        out.push_str("export ");
        out.push_str(&d);
        out.push_str("\n\n");
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}
