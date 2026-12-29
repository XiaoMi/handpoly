use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=fixtures/process_fixture.rs");
    println!("cargo:rerun-if-changed=src/fixtures/process_fixture.rs");
    println!("cargo:rerun-if-changed=fixtures/download_fake_programmer.rs");
    println!("cargo:rerun-if-changed=src/fixtures/download_fake_programmer.rs");
    println!("cargo:rerun-if-env-changed=RUSTC");
    let host = env::var("HOST").expect("Cargo HOST");
    let target = env::var("TARGET").expect("Cargo TARGET");
    if host != target {
        println!("cargo:rustc-env=HAND_PROCESS_FIXTURE=");
        println!("cargo:rustc-env=HAND_PROCESS_FIXTURE_NATIVE=0");
        println!("cargo:rustc-env=HAND_DOWNLOAD_FAKE_PROGRAMMER=");
        println!("cargo:rustc-env=HAND_DOWNLOAD_FAKE_PROGRAMMER_NATIVE=0");
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    let suffix = if target.contains("windows") {
        ".exe"
    } else {
        ""
    };
    // Compile the current sources, not a checked-in/prebuilt binary, and never recurse
    // into Cargo while Cargo holds its build lock.
    for (name, source, crate_name, output) in [
        (
            "process fixture",
            "fixtures/process_fixture.rs",
            "hand_process_fixture",
            out.join(format!("hand-process-fixture{suffix}")),
        ),
        (
            "download fake programmer",
            "fixtures/download_fake_programmer.rs",
            "hand_download_fake_programmer",
            out.join(format!("hand-download-fake-programmer{suffix}")),
        ),
    ] {
        let status = Command::new(env::var_os("RUSTC").expect("Cargo RUSTC"))
            .args(["--edition=2021", "--crate-name", crate_name])
            .arg(source)
            .args(["--target", &target, "-D", "warnings", "-o"])
            .arg(&output)
            .status()
            .unwrap_or_else(|error| panic!("launch native {name} rustc: {error}"));
        assert!(status.success(), "native {name} compilation failed");
    }
    println!(
        "cargo:rustc-env=HAND_PROCESS_FIXTURE={}",
        out.join(format!("hand-process-fixture{suffix}")).display()
    );
    println!("cargo:rustc-env=HAND_PROCESS_FIXTURE_NATIVE=1");
    println!(
        "cargo:rustc-env=HAND_DOWNLOAD_FAKE_PROGRAMMER={}",
        out.join(format!("hand-download-fake-programmer{suffix}"))
            .display()
    );
    println!("cargo:rustc-env=HAND_DOWNLOAD_FAKE_PROGRAMMER_NATIVE=1");
}
