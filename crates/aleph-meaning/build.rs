//! On a Mac, ONNX Runtime asks clang's own library which system it runs on.
//! Rust's has the same function, but loses it when it optimizes a whole program.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let said = Command::new("xcrun").args(["clang", "--print-resource-dir"]).output().expect("Xcode's clang");
    let dir = String::from_utf8_lossy(&said.stdout).trim().to_string();
    println!("cargo:rustc-link-search=native={dir}/lib/darwin");
    println!("cargo:rustc-link-lib=static:-bundle=clang_rt.osx");
}
