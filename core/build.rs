use std::{env, path::PathBuf, process::Command};

fn run(c: &mut Command) {
    assert!(
        c.status().expect("CMake is required").success(),
        "Failed {c:?}"
    );
}

fn main() {
    for name in ["PARAKEET_DIR", "ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_owned();
    let src = root.join("native");
    let deps = env::var_os("PARAKEET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("vendor/parakeet.cpp"));
    assert!(
        deps.join("third_party/ggml/CMakeLists.txt").exists(),
        "Missing inference sources. Run python3 scripts/setup.py"
    );
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed={}/CMakeLists.txt", deps.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let build = out.join("build");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let mut conf = Command::new("cmake");
    conf.arg("-S")
        .arg(&src)
        .arg("-B")
        .arg(&build)
        .arg(format!(
            "-DPARAKEET_DIR={}",
            std::path::absolute(deps).unwrap().display()
        ))
        .arg(format!("-DCMAKE_INSTALL_PREFIX={}", out.display()))
        .arg("-DCMAKE_BUILD_TYPE=Release");
    let arm = arch == "aarch64";
    match os.as_str() {
        "ios" | "macos" => {
            conf.arg(if arm {
                "-DCMAKE_OSX_ARCHITECTURES=arm64"
            } else {
                "-DCMAKE_OSX_ARCHITECTURES=x86_64"
            });
            if !arm {
                // Use the SSE4.2 implementations in the Intel slice, including
                // on Macs running the binary through Rosetta.
                for feature in ["AVX", "AVX2", "FMA", "F16C", "BMI2", "LLAMAFILE"] {
                    conf.arg(format!("-DGGML_{feature}=OFF"));
                }
            }
            if os == "ios" {
                let sim = !arm || env::var("TARGET").unwrap().ends_with("-sim");
                conf.arg("-DCMAKE_SYSTEM_NAME=iOS")
                    .arg("-DCMAKE_OSX_DEPLOYMENT_TARGET=17.0")
                    .arg(if sim {
                        "-DCMAKE_OSX_SYSROOT=iphonesimulator"
                    } else {
                        "-DCMAKE_OSX_SYSROOT=iphoneos"
                    });
            }
        }
        "android" => {
            let ndk = env::var("ANDROID_NDK_HOME")
                .or_else(|_| env::var("ANDROID_NDK_ROOT"))
                .expect("Set ANDROID_NDK_HOME");
            conf.arg(format!(
                "-DCMAKE_TOOLCHAIN_FILE={ndk}/build/cmake/android.toolchain.cmake"
            ))
            .arg("-DANDROID_PLATFORM=android-28")
            .arg("-DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON")
            .arg(if arm {
                "-DANDROID_ABI=arm64-v8a"
            } else {
                "-DANDROID_ABI=x86_64"
            });
        }
        "windows" if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" => {
            conf.arg("-A").arg(if arm { "ARM64" } else { "x64" });
            if env::var("CARGO_CFG_TARGET_FEATURE")
                .unwrap_or_default()
                .split(',')
                .any(|feature| feature == "crt-static")
            {
                conf.arg("-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded");
            }
            if arm {
                conf.args(["-T", "ClangCL"]);
            }
        }
        _ => {}
    }
    run(&mut conf);
    let jobs = env::var("NUM_JOBS")
        .unwrap()
        .parse::<usize>()
        .unwrap()
        .min(8);
    run(Command::new("cmake").arg("--build").arg(build).args([
        "--config",
        "Release",
        "--target",
        "install",
        "--parallel",
        &jobs.to_string(),
    ]));
    println!("cargo:rustc-link-search=native={}/lib", out.display());
    for name in ["sami_bridge", "parakeet", "ggml", "ggml-cpu", "ggml-base"] {
        println!("cargo:rustc-link-lib=static={name}");
    }
    match os.as_str() {
        "ios" | "macos" => {
            println!("cargo:rustc-link-lib=c++");
            println!("cargo:rustc-link-lib=framework=Accelerate");
        }
        "android" => println!("cargo:rustc-link-lib=log"),
        "windows" => {
            // ggml reads the Windows CPU description with RegOpenKeyExA.
            println!("cargo:rustc-link-lib=advapi32");
            if env::var("CARGO_CFG_TARGET_ENV").unwrap() != "msvc" {
                println!("cargo:rustc-link-lib=stdc++");
            }
        }
        _ => println!("cargo:rustc-link-lib=stdc++"),
    }
}
