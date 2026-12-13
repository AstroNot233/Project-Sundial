// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Build the pinned Cubiomes renderer as a bundled native worker.

use axlauncher_storage::WorkerLibrary;
use std::{env, path::Path, process::Command};

const ENGINE: &str = "../../../vendor/cubiomes";

/// Engine directories compiled into the worker; tests and tooling stay out.
const ENGINE_DIRECTORIES: [&str; 7] = [
    "features",
    "loot",
    "loot_tables",
    "barrels",
    "chests",
    "trial_chambers",
    "cjson",
];
/// Worker sources: the protocol loop and the original seed map bridge.
const WORKER_SOURCES: [&str; 8] = [
    "seed-map/worker.c",
    "seed-map/ops.c",
    "seed-map/renderer.c",
    "seed-map/features.c",
    "seed-map/details.c",
    "seed-map/extras.c",
    "seed-map/underground_volume.c",
    "seed-map/ancient_city_layout.c",
];

fn engine_sources(directory: &Path, sources: &mut Vec<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() && ENGINE_DIRECTORIES.contains(&name.as_ref()) {
            engine_sources(&path, sources)?;
        } else if name.ends_with(".c") && name != "tests.c" {
            sources.push(path.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=AXLAUNCHER_SMOKE_SEED_MAP");
    if let Some(image) = env::var_os("AXLAUNCHER_SMOKE_SEED_MAP") {
        let path = Path::new(&image).canonicalize()?;
        println!(
            "cargo:rustc-env=AXLAUNCHER_SEED_MAP_IMAGE={}",
            path.display()
        );
        return Ok(());
    }
    println!("cargo:rerun-if-changed=seed-map");
    println!("cargo:rerun-if-changed={ENGINE}");
    println!("cargo:rerun-if-env-changed=AXOLOTL_CUBIOMES_CC");
    let out = env::var("OUT_DIR")?;
    let image = WorkerLibrary::SeedMap.path(Path::new(&out));
    let mut sources = Vec::new();
    let engine = String::from(ENGINE);
    engine_sources(Path::new(&engine), &mut sources)?;
    sources.sort();
    let os = env::var("CARGO_CFG_TARGET_OS")?;
    let mut compiler = if os == "windows" {
        mingw()?
    } else {
        let mut command = cc::Build::new().get_compiler().to_command();
        command.args([
            "-fPIC",
            if os == "macos" {
                "-dynamiclib"
            } else {
                "-shared"
            },
        ]);
        command
    };

    compiler
        .args([
            "-O3",
            "-g0", // The loot tables omit parameter names, which C2x allows.
            "-std=gnu2x",
            "-fwrapv",
            "-I",
            ENGINE,
        ])
        .args(WORKER_SOURCES)
        .args(&sources)
        .arg("-lm")
        .arg("-o")
        .arg(&image);
    if !compiler.status()?.success() {
        return Err(
            "Cubiomes build failed; check git submodule update --init vendor/cubiomes".into(),
        );
    }
    println!(
        "cargo:rustc-env=AXLAUNCHER_SEED_MAP_IMAGE={}",
        image.display()
    );
    Ok(())
}

fn mingw() -> Result<Command, Box<dyn std::error::Error>> {
    let cc = env::var_os("AXOLOTL_CUBIOMES_CC").unwrap_or_else(|| "gcc".into());
    let arch = env::var("CARGO_CFG_TARGET_ARCH")?;
    let target = Command::new(&cc)
        .arg("-dumpmachine")
        .output()
        .map_err(|e| format!("Install MinGW or set AXOLOTL_CUBIOMES_CC: {e}"))?;
    let machine = String::from_utf8_lossy(&target.stdout);
    assert!(
        target.status.success() && machine.starts_with(&arch) && machine.contains("mingw"),
        "Incompatible MinGW target: {machine}"
    );
    let mut command = Command::new(cc);
    command.args([
        "-shared",
        if arch == "aarch64" {
            "--rtlib=compiler-rt"
        } else {
            "-static-libgcc"
        },
        "-Wl,--export-all-symbols",
        "-Wl,--no-insert-timestamp",
        "-Wl,--image-base,0x180000000",
    ]);
    Ok(command)
}
