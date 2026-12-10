// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{fs, path::Path};

use axlauncher_crash_analysis::{AnalysisInput, analyze};
use axlauncher_spi::game::{CrashKind, ExitStatusFacts, GameTermination};
use serde::Deserialize;

#[derive(Deserialize)]
struct Corpus {
    case: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    path: String,
    #[serde(default)]
    report: bool,
    primary: Option<String>,
    #[serde(default)]
    secondary: Vec<String>,
}

#[test]
fn corpus_preserves_primary_secondary_and_negative_expectations() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../tests/backend/owners/crash_analysis/corpus");
    let corpus: Corpus = toml::from_str(include_str!("../corpus/expectations.toml")).unwrap();
    for case in corpus.case {
        let text = fs::read_to_string(root.join(&case.path)).unwrap();
        let analysis = analyze(&AnalysisInput {
            exit: ExitStatusFacts {
                code: Some(-1),
                signal: None,
            },
            termination: GameTermination::Crashed(CrashKind::Report),
            ready: true,
            console: &[],
            report: case.report.then_some(&text),
            hs_err: None,
            latest: (!case.report).then_some(&text),
            debug: None,
            mods: &[],
        });
        assert_eq!(
            analysis.primary.as_ref().map(|finding| finding.id),
            case.primary.as_deref(),
            "{}",
            case.path
        );
        let secondary = analysis
            .secondary
            .iter()
            .map(|finding| finding.id)
            .collect::<Vec<_>>();
        assert_eq!(secondary, case.secondary, "{}", case.path);
        assert_eq!(
            analysis.unrecognized.is_some(),
            case.primary.is_none(),
            "{}",
            case.path
        );
    }
}
