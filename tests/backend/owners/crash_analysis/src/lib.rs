// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_spi::game::{ConsoleRecord, Stream};
use axlauncher_spi::game::{CrashKind, ExitStatusFacts, GameTermination};

fn input(report: Option<&str>) -> AnalysisInput<'_> {
    AnalysisInput {
        exit: ExitStatusFacts {
            code: Some(-1),
            signal: None,
        },
        termination: GameTermination::Crashed(CrashKind::Report),
        ready: true,
        console: &[],
        report,
        hs_err: None,
        latest: None,
        debug: None,
        mods: &[],
    }
}

#[test]
fn scoped_rules_prefer_terminal_exceptions_and_ignore_normal_runs() {
    let report = "---- Minecraft Crash Report ----\nDescription: Initializing game\njava.lang.RuntimeException: wrapper\nCaused by: java.lang.OutOfMemoryError: Java heap space";
    let mut input = input(Some(report));
    let analysis = analyze(&input);
    assert_eq!(analysis.primary.unwrap().id, "out-of-memory");
    input.termination = GameTermination::Exited;
    let analysis = analyze(&input);
    assert!(analysis.primary.is_none());
    assert!(analysis.secondary.is_empty());
    assert!(analysis.unrecognized.is_none());
}

#[test]
fn every_rule_has_messages_in_both_locales() {
    for (locale, catalog) in [
        (
            "en-US",
            include_str!("../../../../../shared/i18n/locales/en-US.json"),
        ),
        (
            "zh-CN",
            include_str!("../../../../../shared/i18n/locales/zh-CN.json"),
        ),
    ] {
        let messages: serde_json::Value = serde_json::from_str(catalog).unwrap();
        let keys = rules::rules()
            .unwrap()
            .iter()
            .flat_map(|rule| [&rule.definition.title_key, &rule.definition.body_key]);
        for key in keys {
            assert!(messages[key].is_string(), "{locale} is missing {key}");
        }
    }
}

#[test]
fn incidental_errors_do_not_become_a_primary_cause() {
    let mut input = input(None);
    input.latest = Some(
        "[01:02:03] [main/INFO]: Chat mentions java.lang.OutOfMemoryError\n[01:02:04] [main/ERROR]: unrelated warning",
    );
    let analysis = analyze(&input);
    assert!(analysis.primary.is_none());
    assert!(analysis.secondary.is_empty());
    assert!(analysis.unrecognized.is_some());
}

#[test]
fn hotspot_heap_reservation_on_stdout_is_startup_evidence() {
    let console = [ConsoleRecord {
        stream: Stream::Stdout,
        level: None,
        logger: None,
        thread: None,
        text: "Could not reserve enough space for 137438953472 KB object heap".to_owned(),
    }];
    let mut run = input(None);
    run.ready = false;
    run.console = &console;
    assert_eq!(analyze(&run).primary.unwrap().id, "heap-reservation");
    run.ready = true;
    assert!(analyze(&run).primary.is_none());
}

#[test]
fn fabric_dependency_messages_attribute_parenthesized_mod_ids() {
    use axlauncher_mod_metadata::{Loader, ModManifest};

    let text = "---- Minecraft Crash Report ----\nDescription: Initializing game\nnet.fabricmc.loader.impl.FormattedException: Incompatible mods found! Mod 'Indium' (indium) requires version 0.5 of mod 'Sodium' (sodium)";
    let mut run = input(Some(text));
    let mods = ["indium", "sodium", "ium"].map(|name| ModManifest {
        loader: Loader::Fabric,
        id: name.to_owned(),
        version: None,
        name: None,
        mixin_configs: Vec::new(),
    });
    run.mods = &mods;
    assert_eq!(analyze(&run).primary.unwrap().mods, ["indium", "sodium"]);
}

#[test]
fn windows_root_spellings_and_standalone_usernames_are_redacted() {
    let redactor = Redactor::new()
        .unwrap()
        .with_user(Some("root"))
        .unwrap()
        .with_paths([
            (std::path::Path::new(r"D:\Games\My Instance"), "[instance]"),
            (std::path::Path::new(r"D:\Games"), "[game-root]"),
        ])
        .unwrap();
    let (text, counts) =
        redactor.redact(r"\\?\d:\games\My Instance\logs D:/Games/assets ROOT rootdir");
    assert_eq!(text, r"[instance]\logs [game-root]/assets [user] rootdir");
    assert_eq!(counts.user_paths, 3);
    let short = Redactor::new().unwrap().with_user(Some("a")).unwrap();
    assert_eq!(short.redact("Java was a game").0, "Java was a game");
}

#[test]
fn redaction_covers_forge_argument_lists_and_line_separated_arguments() {
    let redactor = Redactor::new().unwrap();
    let args = r#"[--accessToken, previous-token, "--clientId", "client-id", --uuid, player-id, --xuid, account-id]"#;
    let (text, counts) = redactor.redact(args);
    assert_eq!(
        text,
        r#"[--accessToken, [redacted], "--clientId", "[redacted]", --uuid, [redacted], --xuid, [redacted]]"#
    );
    assert_eq!(counts.tokens, 4);
    assert_eq!(redactor.redact(&text).0, text);
    assert_eq!(
        redactor.redact("--accessToken\nother-token").0,
        "--accessToken\n[redacted]"
    );
}

#[test]
fn redaction_covers_identity_tokens_paths_and_addresses_without_mangling_versions() {
    let redactor = Redactor::new()
        .unwrap()
        .with_identity(
            "PlayerName",
            "0123456789abcdef0123456789abcdef",
            Some("1234567890"),
        )
        .unwrap()
        .with_paths([(std::path::Path::new("C:\\Users\\Alice"), "[home]")])
        .unwrap()
        .with_secrets(vec!["top-secret".to_owned()]);
    let original = "PlayerName 01234567-89ab-cdef-0123-456789abcdef 1234567890 --accessToken token-value C:\\Users\\Alice\\.minecraft /home/bob/game 192.168.1.12 2001:db8::1 top-secret version 1.20.1.3 127.0.0.1 0.0.0.0 1.2.3.4.5";
    let (redacted, counts) = redactor.redact(original);
    for secret in [
        "PlayerName",
        "01234567",
        "1234567890",
        "token-value",
        "Alice",
        "bob",
        "192.168.1.12",
        "2001:db8::1",
        "top-secret",
    ] {
        assert!(!redacted.contains(secret), "{redacted}");
    }
    for retained in ["1.20.1.3", "127.0.0.1", "0.0.0.0", "1.2.3.4.5"] {
        assert!(redacted.contains(retained), "{redacted}");
    }
    assert!(counts.tokens >= 2 && counts.player >= 3 && counts.ips >= 2);
}

#[test]
fn every_rule_has_a_positive_scoped_example() {
    let examples = [
        (
            "out-of-memory",
            "java.lang.OutOfMemoryError: Java heap space",
        ),
        ("heap-reservation", "Could not reserve enough space"),
        (
            "java-version",
            "java.lang.UnsupportedClassVersionError: class version 65",
        ),
        (
            "java-module-access",
            "java.lang.reflect.InaccessibleObjectException: java.base",
        ),
        ("openj9", "OpenJ9 failed"),
        (
            "fabric-dependencies",
            "net.fabricmc.loader.discovery.ModResolutionException: Could not find required mod",
        ),
        (
            "forge-dependencies",
            "Missing or unsupported mandatory dependencies:",
        ),
        ("incompatible-mods", "Incompatible mods found!"),
        ("duplicate-mods", "DuplicateModsFoundException"),
        (
            "mixin",
            "org.spongepowered.asm.mixin.throwables.MixinApplyError",
        ),
        (
            "mixin-tweaker",
            "java.lang.ClassNotFoundException: MixinTweaker",
        ),
        ("forge-installation", "Cannot find launch target fmlclient"),
        ("graphics-driver", "# C [nvoglv64.dll+0x124]"),
        (
            "opengl",
            "java.lang.IllegalStateException: The driver does not appear to support OpenGL",
        ),
        (
            "signer-mismatch",
            "java.lang.SecurityException: signer information does not match",
        ),
        ("block-crash", "Block location: World: 1, 2, 3"),
        ("entity-crash", "Entity's Exact location: 1, 2, 3"),
        (
            "manual-debug-crash",
            "java.lang.Throwable: Manually triggered debug crash",
        ),
    ];
    for rule in rules::rules().unwrap() {
        let example = examples
            .iter()
            .find(|(id, _)| *id == rule.definition.id)
            .unwrap()
            .1;
        assert!(rule.pattern.is_match(example), "{}", rule.definition.id);
    }
}

#[test]
fn budgets_prioritize_crash_reports_and_truncate_at_utf8_boundaries() {
    let files = [
        Candidate {
            name: "latest.log".into(),
            content: "中".repeat(1000),
            priority: 3,
        },
        Candidate {
            name: "crash.txt".into(),
            content: "important".into(),
            priority: 0,
        },
    ];
    let selected = select(
        &files,
        Limits {
            files: 200,
            bytes: 400,
        },
    );
    assert_eq!(selected[0].name, "crash.txt");
    assert!(
        selected
            .iter()
            .map(|file| file.content.len())
            .sum::<usize>()
            <= 400
    );
    assert!(selected[1].content.contains("lines omitted"));
}

#[test]
fn jvm_stderr_is_scoped_separately_from_chat() {
    let console = [ConsoleRecord {
        stream: Stream::Stderr,
        level: None,
        logger: None,
        thread: None,
        text: "Could not reserve enough space".into(),
    }];
    let mut input = input(None);
    input.console = &console;
    assert_eq!(analyze(&input).primary.unwrap().id, "heap-reservation");
}

#[test]
fn log_events_parse_standard_and_loader_logger_formats() {
    let events = LogEvent::parse(
        "[12:34:56] [main/ERROR] (org.example.Loader): failed\n[12:34:57] [main/FATAL] [ne.mi.ModLoader/CORE]: stopped",
    );
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].thread, "main");
    assert_eq!(events[0].level, "ERROR");
    assert_eq!(events[0].logger.as_deref(), Some("org.example.Loader"));
    assert_eq!(events[0].message, "failed");
    assert_eq!(events[1].logger.as_deref(), Some("ne.mi.ModLoader"));
    assert_eq!(events[1].level, "FATAL");
    assert_eq!(events[1].message, "stopped");
}

#[test]
fn crash_report_details_and_a_manually_triggered_crash_are_recognized() {
    for (text, id) in [
        (
            "java.lang.Throwable: Manually triggered debug crash",
            "manual-debug-crash",
        ),
        (
            "\tFailure message: Mod example requires example_api 2.0 or above",
            "forge-dependencies",
        ),
        ("\tBlock location: World: (1,2,3)", "block-crash"),
        (
            "\tEntity's Exact location: 1.00, 2.00, 3.00",
            "entity-crash",
        ),
    ] {
        let report =
            format!("---- Minecraft Crash Report ----\nDescription: Unexpected error\n{text}");
        assert_eq!(analyze(&input(Some(&report))).primary.unwrap().id, id);
    }
}
