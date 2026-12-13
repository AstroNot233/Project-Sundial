use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-env-changed=AXLAUNCHER_ACCOUNT_IMAGE");
    let out = PathBuf::from(env::var("OUT_DIR")?);
    let image = match env::var("AXLAUNCHER_ACCOUNT_IMAGE") {
        Ok(path) => path,
        Err(env::VarError::NotPresent) => build_account_image(&out)?,
        Err(error) => return Err(error.into()),
    };
    fs::write(
        out.join("worker_images.rs"),
        format!("define_worker_images!({image:?});"),
    )?;
    Ok(())
}

fn build_account_image(out: &Path) -> Result<String, Box<dyn std::error::Error>> {
    for input in [
        "scripts/desktop.ts",
        ".cargo/config.toml",
        "Cargo.toml",
        "Cargo.lock",
        "backend/contracts/domain",
        "backend/contracts/network_spi",
        "backend/contracts/spi",
        "backend/owners/network",
        "backend/owners/observability",
        "backend/owners/storage",
        "backend/workers/accounts",
        "backend/workers/host",
        "shared/attributes",
        "vendor/cubiomes",
    ] {
        println!("cargo::rerun-if-changed=../../{input}");
    }
    println!("cargo::rerun-if-env-changed=AXOLOTL_CUBIOMES_CC");
    let target_dir = out.join("accounts");
    let output = Command::new("node")
        .args(["../../scripts/desktop.ts", "account-image"])
        .env("CARGO_TARGET_DIR", &target_dir)
        .env("CARGO_BUILD_BUILD_DIR", &target_dir)
        .env("CARGO_BUILD_TARGET", env::var("TARGET")?)
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .stderr(std::process::Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err(format!("Account worker build failed with {}", output.status).into());
    }
    Ok(String::from_utf8(output.stdout)?)
}
