use std::process::Command;
use std::path::PathBuf;

fn main() {
    tauri_build::build();

    // Only compile Swift bridge on macOS
    #[cfg(target_os = "macos")]
    {
        let swift_src = PathBuf::from("swift/ax_bridge.swift");
        let out_dir = std::env::var("OUT_DIR").unwrap();
        let obj_path = format!("{}/ax_bridge.o", out_dir);

        // Find the macOS SDK path
        let sdk_output = Command::new("xcrun")
            .args(["--sdk", "macosx", "--show-sdk-path"])
            .output()
            .expect("Failed to find macOS SDK");
        let sdk_path = String::from_utf8(sdk_output.stdout)
            .unwrap()
            .trim()
            .to_string();

        // Compile Swift to object file
        let status = Command::new("swiftc")
            .args([
                "-c",
                swift_src.to_str().unwrap(),
                "-o",
                &obj_path,
                "-sdk",
                &sdk_path,
                "-target",
                &format!(
                    "{}-apple-macosx14.0",
                    std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "arm64".to_string())
                ),
                "-parse-as-library",
                "-emit-object",
                "-O",
                "-suppress-warnings",
            ])
            .status()
            .expect("Failed to compile Swift bridge");

        assert!(status.success(), "Swift compilation failed");

        // Link the object file
        println!("cargo:rustc-link-arg={}", obj_path);

        // Link required frameworks
        println!("cargo:rustc-link-lib=framework=ApplicationServices");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=ImageIO");

        // Link Swift runtime
        let swift_lib_output = Command::new("xcrun")
            .args(["--toolchain", "default", "--find", "swift"])
            .output()
            .expect("Failed to find swift");
        let swift_path = String::from_utf8(swift_lib_output.stdout)
            .unwrap()
            .trim()
            .to_string();
        // Swift lib dir is typically: /usr/lib/swift
        // But also need toolchain libs
        let toolchain_lib = PathBuf::from(&swift_path)
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("lib/swift/macosx");
        if toolchain_lib.exists() {
            println!(
                "cargo:rustc-link-search=native={}",
                toolchain_lib.display()
            );
        }
        println!("cargo:rustc-link-search=native=/usr/lib/swift");

        // Rebuild if Swift source changes
        println!("cargo:rerun-if-changed=swift/ax_bridge.swift");
    }
}
