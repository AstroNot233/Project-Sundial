// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{ArgToken, TokenKind, is_valid_issue_id, unquote_string, validate_args};

fn ident(name: &str, span: usize) -> ArgToken<usize> {
    ArgToken {
        kind: TokenKind::Ident(name.to_owned()),
        span,
    }
}

fn equals(span: usize) -> ArgToken<usize> {
    ArgToken {
        kind: TokenKind::Equals,
        span,
    }
}

fn comma(span: usize) -> ArgToken<usize> {
    ArgToken {
        kind: TokenKind::Comma,
        span,
    }
}

fn literal(raw: &str, span: usize) -> ArgToken<usize> {
    ArgToken {
        kind: TokenKind::Literal(raw.to_owned()),
        span,
    }
}

#[test]
fn accepts_required_reason_and_remove_when_fields() {
    let tokens = [
        ident("reason", 1),
        equals(2),
        literal("\"Pre-1.13 flat game arguments\"", 3),
        comma(4),
        ident("remove_when", 5),
        equals(6),
        literal("\"Minecraft versions prior to 1.13 are dropped\"", 7),
    ];
    assert_eq!(validate_args(&tokens, 0), Ok(()));
}

#[test]
fn accepts_optional_issue_and_trailing_comma() {
    let tokens = [
        ident("reason", 1),
        equals(2),
        literal("r#\"Legacy \"manual\" key in javas.json\"#", 3),
        comma(4),
        ident("remove_when", 5),
        equals(6),
        literal("\"javas.json schema 2\"", 7),
        comma(8),
        ident("issue", 9),
        equals(10),
        literal("\"AXL-104\"", 11),
        comma(12),
    ];
    assert_eq!(validate_args(&tokens, 0), Ok(()));
}

#[test]
fn rejects_missing_or_blank_required_fields() {
    assert!(validate_args::<usize>(&[], 0).is_err());

    let missing_remove = [ident("reason", 1), equals(2), literal("\"Only reason\"", 3)];
    let error = validate_args(&missing_remove, 0).expect_err("remove_when is required");
    assert!(error.message.contains("remove_when"));

    let blank_reason = [
        ident("reason", 1),
        equals(2),
        literal("\"   \"", 3),
        comma(4),
        ident("remove_when", 5),
        equals(6),
        literal("\"schema 2\"", 7),
    ];
    let blank = validate_args(&blank_reason, 0).expect_err("blank reason must fail");
    assert_eq!(blank.span, 3);
}

#[test]
fn rejects_unknown_duplicate_and_malformed_issue_arguments() {
    let unknown = [ident("kind", 1), equals(2), literal("\"legacy\"", 3)];
    assert!(validate_args(&unknown, 0).is_err());

    let duplicate = [
        ident("reason", 1),
        equals(2),
        literal("\"first\"", 3),
        comma(4),
        ident("reason", 5),
        equals(6),
        literal("\"second\"", 7),
        comma(8),
        ident("remove_when", 9),
        equals(10),
        literal("\"later\"", 11),
    ];
    let dup_error = validate_args(&duplicate, 0).expect_err("duplicate key must fail");
    assert_eq!(dup_error.span, 5);

    assert!(is_valid_issue_id("AXL-1"));
    assert!(is_valid_issue_id("MC2-99"));
    assert!(!is_valid_issue_id("axl-1"));
    assert!(!is_valid_issue_id("AXL-0"));
    assert!(!is_valid_issue_id("#42"));
}

#[test]
fn unquotes_escaped_and_raw_string_literals() {
    assert_eq!(
        unquote_string("\"line\\nwith \\\"quotes\\\" and \\x41 \\u{3bb}\""),
        Some("line\nwith \"quotes\" and A λ".to_owned())
    );
    assert_eq!(
        unquote_string("r##\"raw \"quoted\" #text\"##"),
        Some("raw \"quoted\" #text".to_owned())
    );
    assert_eq!(unquote_string("'c'"), None);
    assert_eq!(unquote_string("b\"bytes\""), None);
    assert_eq!(unquote_string("42"), None);
}
