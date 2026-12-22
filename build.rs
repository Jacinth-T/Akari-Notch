use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let ico = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("icons/icon.ico");
    if !ico.exists() {
        return;
    }

    let rc_path = out_dir.join("app.rc");
    let res_path = out_dir.join("app.res");
    let ico_escaped = ico.to_string_lossy().replace('\\', "\\\\");
    fs::write(
        &rc_path,
        format!("1 ICON \"{ico_escaped}\"\n"),
    )
    .expect("write app.rc");

    // Locate rc.exe in Windows Kits.
    let rc_exe = find_rc_exe();
    if let Some(rc) = rc_exe {
        let status = Command::new(rc)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status();
        if let Ok(st) = status {
            if st.success() {
                println!("cargo:rustc-link-arg={}", res_path.display());
            }
        }
    }
}

fn find_rc_exe() -> Option<PathBuf> {
    let pf86 = env::var_os("ProgramFiles(x86)").map(PathBuf::from)?;
    let bin = pf86.join("Windows Kits").join("10").join("bin");
    let mut best: Option<(String, PathBuf)> = None;
    for entry in fs::read_dir(bin).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let candidate = entry.path().join("x64").join("rc.exe");
        if candidate.exists() && best.as_ref().is_none_or(|(b, _)| name > *b) {
            best = Some((name, candidate));
        }
    }
    best.map(|(_, p)| p)
}
