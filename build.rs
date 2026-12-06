//! Windows resources: the exe icon and a manifest asking for administrator rights (Valorant runs elevated and
//! Windows hides its keystrokes from non-admin programs, so a double-click on the exe shows the UAC prompt).
use embed_manifest::manifest::ExecutionLevel;
use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    // icon + manifest need RC.EXE from the Windows SDK; without it keep at least the admin manifest
    if std::panic::catch_unwind(|| embed_resource::compile("app.rc", embed_resource::NONE)).is_err() {
        println!("cargo:warning=иконка exe не встроена (не найден RC.EXE из Windows SDK)");
        embed_manifest(new_manifest("InVision").requested_execution_level(ExecutionLevel::RequireAdministrator))
            .expect("unable to embed manifest");
    }
}
