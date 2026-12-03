// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_storage::GameLayout;

const FINISHED_SHA1: &str = "f957097d7a22775f6bea41b46cae4d14274dac9f";

fn outputs_are_current(
    processor: &Processor,
    libraries: &Path,
    version: &Version,
    values: &[(&str, OsString)],
) -> bool {
    let game = GameDir::new(libraries.parent().unwrap(), GameLayout::Axolotl);
    let outputs = output_paths(processor, &game, version, values).unwrap();
    !outputs.is_empty() && outputs.iter().all(|output| output.current(false))
}

fn version(
    processors: Vec<Processor>,
    data: BTreeMap<String, axlauncher_launch::version::DataEntry>,
) -> Version {
    Version {
        id: "1.20.2-neoforge".into(),
        kind: "release".into(),
        release_time: None,
        main_class: "cpw.mods.bootstraplauncher.BootstrapLauncher".into(),
        libraries: Vec::new(),
        arguments: None,
        minecraft_arguments: None,
        asset_index: None,
        assets: None,
        java_version: None,
        inherits_from: None,
        jar: Some("1.20.2".into()),
        downloads: None,
        logging: None,
        processors,
        data,
    }
}

#[test]
fn a_server_only_step_is_not_the_client_s() {
    let server = Processor {
        jar: "net.neoforged:installertools:1".into(),
        classpath: Vec::new(),
        args: Vec::new(),
        outputs: BTreeMap::new(),
        sides: Some(vec!["server".into()]),
    };
    let client = Processor {
        sides: Some(vec!["client".into()]),
        ..server.clone()
    };
    let both = Processor {
        sides: None,
        ..server.clone()
    };

    assert!(!ProcessorFiles::applies(&server));
    assert!(ProcessorFiles::applies(&client));
    assert!(ProcessorFiles::applies(&both));
}

#[test]
fn a_binary_patcher_output_counts_as_current_when_it_exists() {
    let root = tempfile::tempdir().expect("temp");
    let output = root.path().join("patched.jar");
    std::fs::write(&output, b"jar").expect("output");

    let processor = Processor {
        jar: "net.neoforged.installertools:binarypatcher:1".into(),
        classpath: Vec::new(),
        args: vec![
            "--clean".into(),
            "{MC_SRG}".into(),
            "--output".into(),
            output.display().to_string(),
        ],
        outputs: BTreeMap::new(),
        sides: None,
    };
    let version = version(Vec::new(), BTreeMap::new());

    assert!(outputs_are_current(
        &processor,
        Path::new("libs"),
        &version,
        &[],
    ));
}

#[test]
fn a_declared_output_whose_digest_does_not_match_is_not_current() {
    let root = tempfile::tempdir().expect("temp");
    let output = root.path().join("patched.jar");
    std::fs::write(&output, b"interrupted write").expect("output");
    let patched_sha = "0000000000000000000000000000000000000000";

    let processor = Processor {
        jar: "net.neoforged.installertools:binarypatcher:1".into(),
        classpath: Vec::new(),
        args: Vec::new(),
        outputs: BTreeMap::from([(output.display().to_string(), patched_sha.to_string())]),
        sides: None,
    };
    let version = version(Vec::new(), BTreeMap::new());

    // The file exists but is not what the installer said the step writes, so
    // the step that would repair it must run.
    assert!(!outputs_are_current(
        &processor,
        Path::new("libs"),
        &version,
        &[],
    ));
}

#[test]
fn a_declared_output_whose_digest_matches_is_current() {
    let root = tempfile::tempdir().expect("temp");
    let output = root.path().join("patched.jar");
    std::fs::write(&output, b"finished").expect("output");
    let sha = FINISHED_SHA1.to_owned();

    let processor = Processor {
        jar: "net.neoforged.installertools:binarypatcher:1".into(),
        classpath: Vec::new(),
        args: Vec::new(),
        outputs: BTreeMap::from([(output.display().to_string(), sha)]),
        sides: None,
    };
    let version = version(Vec::new(), BTreeMap::new());

    assert!(outputs_are_current(
        &processor,
        Path::new("libs"),
        &version,
        &[],
    ));
}

#[test]
fn a_digest_stated_as_a_template_is_resolved_before_the_check() {
    let root = tempfile::tempdir().expect("temp");
    let output = root.path().join("patched.jar");
    std::fs::write(&output, b"finished").expect("output");

    let processor = Processor {
        jar: "net.neoforged.installertools:binarypatcher:1".into(),
        classpath: Vec::new(),
        args: Vec::new(),
        outputs: BTreeMap::from([(output.display().to_string(), "{PATCHED_SHA}".into())]),
        sides: None,
    };
    let version = version(Vec::new(), BTreeMap::new());
    let values = [("PATCHED_SHA", FINISHED_SHA1.to_owned().into())];

    assert!(outputs_are_current(
        &processor,
        Path::new("libs"),
        &version,
        &values,
    ));
}

#[test]
fn a_step_with_no_declared_or_inferable_output_always_runs() {
    let processor = Processor {
        jar: "net.neoforged.installertools:installertools:1".into(),
        classpath: Vec::new(),
        args: vec!["--task".into(), "MCP_DATA".into()],
        outputs: BTreeMap::new(),
        sides: None,
    };
    let version = version(Vec::new(), BTreeMap::new());

    assert!(!outputs_are_current(
        &processor,
        Path::new("libs"),
        &version,
        &[],
    ));
}
