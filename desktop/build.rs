use std::{env, path::PathBuf, process::Command};

fn windows_icon() {
    println!("cargo:rerun-if-changed=icon.rc");
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let target = env::var("TARGET").unwrap();
    let (mut compiler, resource) = if target.ends_with("-msvc") {
        let mut rc = Command::new("rc.exe");
        // A regular shell may not have the Windows SDK on PATH.
        if let Some(cl) = cc::windows_registry::find_tool(&target, "cl.exe") {
            rc.envs(cl.get_envs());
        }
        rc.args(["/nologo", "/fo"]);
        (rc, out.join("icon.res"))
    } else {
        let mut rc = Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()));
        rc.args(["-O", "coff", "-o"]);
        (rc, out.join("icon.o"))
    };
    match compiler.arg(&resource).arg("icon.rc").status() {
        Ok(status) if status.success() => println!("cargo:rustc-link-arg={}", resource.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            println!("cargo:warning=Windows resource compiler missing, omitting executable icon");
        }
        result => panic!("Failed to compile the Windows icon: {result:?}"),
    }
}

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_icon();
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/mic.m");
        cc::Build::new()
            .file("src/mic.m")
            .flag("-fobjc-arc")
            .compile("mic_access");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
        println!("cargo:rustc-link-lib=framework=CoreAudio");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
}
