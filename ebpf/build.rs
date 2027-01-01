use which::which;

/// Rebuild when the bpf-linker binary changes (same trick as aya-template).
fn main() {
    if let Ok(p) = which("bpf-linker") {
        println!("cargo:rerun-if-changed={}", p.display());
    }
}
