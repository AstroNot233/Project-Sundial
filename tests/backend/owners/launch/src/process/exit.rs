// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn a_visible_window_waits_for_texture_activity_to_settle() {
    let visible = Instant::now() - WINDOW_SETTLE;
    let mut facts = ExitFacts::default();
    facts.observe_window(visible, &|_| {});
    assert!(!facts.is_ready());
    facts.observe(ConsoleFact::LoadingResources, &|_| {});
    facts.observe_window(visible, &|_| {});
    assert!(!facts.is_ready());
    facts.loading_at = Some(visible);
    facts.observe_window(visible, &|signal| assert_eq!(signal, GameSignal::Ready));
    assert!(facts.is_ready());
}

#[test]
fn terminal_classification_covers_startup_runtime_and_stop_precedence() {
    use GameTermination::*;
    let cases = [
        (
            ExitFacts::default(),
            StartupFailed(StartupFailure::ExitedBeforeReady),
        ),
        (
            ExitFacts {
                jvm_init: true,
                ..Default::default()
            },
            StartupFailed(StartupFailure::JvmInit),
        ),
        (
            ExitFacts {
                report: true,
                ..Default::default()
            },
            StartupFailed(StartupFailure::CrashedDuringInit),
        ),
        (
            ExitFacts {
                stopping: true,
                status: ExitStatusFacts {
                    code: Some(0),
                    signal: None,
                },
                ..Default::default()
            },
            Exited,
        ),
        (
            ExitFacts {
                ready: true,
                status: ExitStatusFacts {
                    code: Some(0),
                    signal: None,
                },
                ..Default::default()
            },
            Exited,
        ),
    ];
    for (facts, expected) in cases {
        assert_eq!(classify(&facts), expected);
    }
}

#[test]
fn runtime_evidence_and_stop_intent_determine_the_terminal() {
    use GameTermination::*;
    let cases = [
        (
            ExitFacts {
                ready: true,
                report: true,
                ..Default::default()
            },
            Crashed(CrashKind::Report),
        ),
        (
            ExitFacts {
                ready: true,
                unsaved: true,
                ..Default::default()
            },
            Crashed(CrashKind::ReportUnsaved),
        ),
        (
            ExitFacts {
                ready: true,
                native: true,
                ..Default::default()
            },
            Crashed(CrashKind::Native),
        ),
        (
            ExitFacts {
                ready: true,
                status: ExitStatusFacts {
                    code: Some(7),
                    signal: None,
                },
                ..Default::default()
            },
            Crashed(CrashKind::AbnormalExit),
        ),
        (
            ExitFacts {
                stop_requested: true,
                ready: true,
                native: true,
                ..Default::default()
            },
            Stopped,
        ),
    ];
    for (facts, expected) in cases {
        assert_eq!(classify(&facts), expected);
    }
}

#[test]
fn minecraft_report_codes_precede_native_status_detection() {
    for (code, expected) in [(-1, CrashKind::Report), (-2, CrashKind::ReportUnsaved)] {
        #[cfg(unix)]
        let code = code & 255;
        let facts = ExitFacts {
            ready: true,
            status: ExitStatusFacts {
                code: Some(code),
                signal: None,
            },
            ..Default::default()
        };
        assert_eq!(classify(&facts), GameTermination::Crashed(expected));
    }
    #[cfg(windows)]
    assert_eq!(
        classify(&ExitFacts {
            ready: true,
            status: ExitStatusFacts {
                code: Some(0xc0000005u32 as i32),
                signal: None
            },
            ..Default::default()
        }),
        GameTermination::Crashed(CrashKind::Native)
    );
}
