// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::SystemJava;

#[test]
fn inspection_keeps_the_declared_parent_and_reports_matching_java() {
    let fixture = Fixture::new();
    let mut request = fixture.request();
    request.version_id = "with-loader".into();
    write_file(
        &fixture
            .game_root()
            .join("versions/with-loader/with-loader.json"),
        br#"{"id":"with-loader","inheritsFrom":"1.21"}"#,
    );

    let inspection = inspect_version(&FakeJava::found(fixture.java()), &request).expect("inspect");
    assert_eq!(inspection.parent(), Some(VERSION_ID));
    assert_eq!(inspection.version().main_class, MAIN_CLASS);
    assert_eq!(inspection.java(), Some(fixture.java().as_path()));
    assert!(!fixture.natives_directory().exists());
}

#[test]
fn a_missing_version_document_reports_the_path_it_tried() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.version_document()).expect("remove the document");
    let java = FakeJava::found(fixture.java());

    let error = finish(launch(&java, &Recorder::default(), fixture.request()))
        .expect_err("no version document");

    match &error {
        FlowError::VersionDocument {
            source: VersionError::Read { path, .. },
        } => assert_eq!(path, &fixture.version_document()),
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(
        error
            .to_string()
            .contains(&fixture.version_document().display().to_string())
    );
}

#[test]
fn a_missing_java_reports_no_java() {
    let fixture = Fixture::new();
    let java = FakeJava::missing();

    let error = finish(launch(
        &java,
        &Recorder::default(),
        fixture.request_with_java(None),
    ))
    .expect_err("no java");

    assert!(matches!(error, FlowError::NoJava), "unexpected: {error:?}");
}

#[test]
fn a_missing_client_jar_reports_the_plan_error() {
    let fixture = Fixture::new();
    fs::remove_file(fixture.client_jar()).expect("remove the client jar");
    let expected = fixture.client_jar();
    let java = FakeJava::found(fixture.java());

    let error =
        finish(launch(&java, &Recorder::default(), fixture.request())).expect_err("no client jar");

    match &error {
        FlowError::Plan {
            source: PlanError::NoClientJar { path },
        } => assert_eq!(path, &expected),
        other => panic!("unexpected error: {other:?}"),
    }
    let source = std::error::Error::source(&error).expect("the plan error is the source");
    assert!(
        source.downcast_ref::<PlanError>().is_some(),
        "the source should be the plan's own error"
    );
}

#[test]
fn the_system_provider_resolves_the_preferred_executable() {
    let fixture = Fixture::new();
    let java = SystemJava::with_environment(None, None);

    let outcome = finish(launch(&java, &Recorder::default(), fixture.request()))
        .expect("the preferred java exists");

    assert_eq!(
        outcome.command.program,
        fixture.java().display().to_string()
    );
}

#[test]
fn the_system_provider_reports_no_java_without_one_to_use() {
    let fixture = Fixture::new();
    let java = SystemJava::with_environment(None, None);

    let error = finish(launch(
        &java,
        &Recorder::default(),
        fixture.request_with_java(None),
    ))
    .expect_err("nothing configured");

    assert!(matches!(error, FlowError::NoJava), "unexpected: {error:?}");
}
