// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{env, fs, io, io::Write, path::PathBuf};

use axlauncher_storage::ManagedFile;
use sha2::{Digest, Sha256};
use xz2::write::XzEncoder;

const MAX_DISTRIBUTION_BYTES: usize = 3_500_000;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(
        env::var_os("CARGO_MANIFEST_DIR").ok_or("Cargo supplies the manifest directory")?,
    );
    let source = ManagedFile::ContentNamesSource.path(&root);
    println!("cargo:rerun-if-changed=data");
    let database = match fs::read(&source) {
        Ok(database) => database,
        Err(error) if error.kind() == io::ErrorKind::NotFound => bundled_names()?,
        Err(error) => return Err(error.into()),
    };
    let version = hex::encode(Sha256::digest(&database));
    let destination = PathBuf::from(env::var("OUT_DIR")?);
    let mut encoder = XzEncoder::new(Vec::new(), 6);
    encoder.write_all(&database)?;
    let compressed = encoder.finish()?;
    if compressed.len() > MAX_DISTRIBUTION_BYTES {
        return Err("compressed names database exceeds the distribution size limit".into());
    }
    let archive = ManagedFile::ContentNamesArchive.path(&destination);
    fs::write(&archive, compressed)?;
    println!(
        "cargo:rustc-env=CONTENT_NAMES_ARCHIVE={}",
        archive.display()
    );
    println!("cargo:rustc-env=CONTENT_NAMES_VERSION={version}");
    Ok(())
}

fn bundled_names() -> rusqlite::Result<Vec<u8>> {
    let mut connection = rusqlite::Connection::open_in_memory()?;
    connection.execute_batch(include_str!("data/schema.sql"))?;
    connection.execute_batch(include_str!("data/bundled-names.sql"))?;
    Ok(connection.serialize(rusqlite::MAIN_DB)?.to_vec())
}
