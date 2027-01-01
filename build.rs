//! Linux only: put the eBPF object at OUT_DIR/whotop-ebpf so the binary can
//! embed it. Built from ebpf/ with nightly + bpf-linker when both are present
//! (the development path), otherwise the committed bpf/whotop-ebpf.o is used
//! (the `cargo install` path). Other platforms: no-op.

fn main() -> anyhow::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        use anyhow::Context as _;
        use std::path::Path;
        let out = std::env::var("OUT_DIR").context("OUT_DIR")?;
        let dst = Path::new(&out).join("whotop-ebpf");
        let src_crate = Path::new("ebpf");
        let prebuilt = Path::new("bpf/whotop-ebpf.o");
        println!("cargo:rerun-if-changed=ebpf/src");
        println!("cargo:rerun-if-changed=ebpf/Cargo.toml");
        println!("cargo:rerun-if-changed=src/collect/net/bpf_types.rs");
        println!("cargo:rerun-if-changed=bpf/whotop-ebpf.o");
        println!("cargo:rerun-if-env-changed=WHOTOP_PREBUILT_BPF");
        let have_tools = which::which("bpf-linker").is_ok()
            && std::process::Command::new("rustup").args(["run", "nightly", "rustc", "--version"]).output().map(|o| o.status.success()).unwrap_or(false);
        let force_prebuilt = std::env::var_os("WHOTOP_PREBUILT_BPF").is_some();
        if src_crate.join("Cargo.toml").exists() && have_tools && !force_prebuilt {
            let root_dir = std::fs::canonicalize(src_crate)?;
            let ebpf = aya_build::Package { name: "whotop-ebpf", root_dir: root_dir.to_str().context("utf-8 path")?, ..Default::default() };
            aya_build::build_ebpf([ebpf], aya_build::Toolchain::default())?;
            // Keep the committed copy current so the crates.io path ships what we test.
            if Path::new("ebpf").exists() {
                let _ = std::fs::create_dir_all("bpf");
                let _ = std::fs::copy(&dst, prebuilt);
            }
        } else if prebuilt.exists() {
            println!("cargo:warning=using prebuilt eBPF object bpf/whotop-ebpf.o (install nightly + bpf-linker to build ebpf/ from source)");
            std::fs::copy(prebuilt, &dst).context("copying prebuilt eBPF object")?;
        } else {
            anyhow::bail!("no eBPF object: install nightly (with rust-src) and bpf-linker, or provide bpf/whotop-ebpf.o");
        }
    }
    Ok(())
}
