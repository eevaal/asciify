//! Compile the native capture helper alongside the local Cargo build.
use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=native");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    #[cfg(windows)]
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
        build_windows(&out);
    }
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos" {
        let contents = out.join("ASCIIFY Capture.app/Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::copy("native/Info.plist", contents.join("Info.plist")).unwrap();
        let helper = contents.join("MacOS/ASCIIFYCapture");
        let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
            "aarch64" => "arm64",
            "x86_64" => "x86_64",
            _ => return,
        };
        assert!(
            Command::new("xcrun")
                .args(["swiftc", "-swift-version", "5", "-O", "-target"])
                .arg(format!("{arch}-apple-macos14.0"))
                .args(["native/main.swift", "-o"])
                .arg(&helper)
                .status()
                .unwrap()
                .success()
        );
        println!("cargo:rustc-env=ASCIIFY_HELPER={}", helper.display());
    }
}

#[cfg(windows)]
fn build_windows(out: &std::path::Path) {
    let compiler = cc::Build::new().cpp(true).get_compiler();
    let helper = out.join("ASCIIFYCapture.exe");
    let source =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("native/windows.cpp");
    let mut command = compiler.to_command();
    assert!(
        command
            .current_dir(out)
            .args(["/nologo", "/std:c++20", "/EHsc", "/bigobj", "/O2", "/utf-8"])
            .arg(source)
            .args([
                "/FeASCIIFYCapture.exe",
                "/link",
                "windowsapp.lib",
                "d3d11.lib",
                "user32.lib"
            ])
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-env=ASCIIFY_HELPER={}", helper.display());
}
