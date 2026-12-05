// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Pure validation of `#[compat(...)]` metadata tokens without runtime `proc_macro` dependencies.

const HEX_DIGITS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TokenKind {
    Ident(String),
    Equals,
    Comma,
    Literal(String),
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArgToken<S> {
    pub(crate) kind: TokenKind,
    pub(crate) span: S,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ValidationError<S> {
    pub(crate) message: String,
    pub(crate) span: S,
}

#[derive(Default)]
struct SeenFields {
    reason: bool,
    remove_when: bool,
    issue: bool,
}

/// Validates comma-separated `key = "..."` pairs inside `#[compat(...)]`.
pub(crate) fn validate_args<S: Copy>(
    tokens: &[ArgToken<S>],
    fallback: S,
) -> Result<(), ValidationError<S>> {
    if tokens.is_empty() {
        return Err(ValidationError {
            message: "#[compat(...)] requires `reason = \"...\"` and `remove_when = \"...\"`"
                .to_owned(),
            span: fallback,
        });
    }
    let mut seen = SeenFields::default();
    let mut cursor = 0;
    while cursor < tokens.len() {
        cursor = parse_entry(tokens, cursor, &mut seen)?;
    }
    if !seen.reason {
        return Err(ValidationError {
            message: "missing required `reason = \"...\"` in #[compat(...)]".to_owned(),
            span: fallback,
        });
    }
    if !seen.remove_when {
        return Err(ValidationError {
            message: "missing required `remove_when = \"...\"` in #[compat(...)]".to_owned(),
            span: fallback,
        });
    }
    Ok(())
}

fn parse_entry<S: Copy>(
    tokens: &[ArgToken<S>],
    cursor: usize,
    seen: &mut SeenFields,
) -> Result<usize, ValidationError<S>> {
    let Some(key_token) = tokens.get(cursor) else {
        return Ok(cursor);
    };
    let TokenKind::Ident(key) = &key_token.kind else {
        return Err(ValidationError {
            message:
                "expected an argument name (`reason`, `remove_when`, or `issue`) in #[compat(...)]"
                    .to_owned(),
            span: key_token.span,
        });
    };
    let Some(equals) = tokens.get(cursor + 1) else {
        return Err(ValidationError {
            message: format!("expected `= \"...\"` after `{key}` in #[compat(...)]"),
            span: key_token.span,
        });
    };
    if equals.kind != TokenKind::Equals {
        return Err(ValidationError {
            message: format!("expected `=` after `{key}` in #[compat(...)]"),
            span: equals.span,
        });
    }
    let Some(value_token) = tokens.get(cursor + 2) else {
        return Err(ValidationError {
            message: format!("expected a string literal value for `{key}` in #[compat(...)]"),
            span: equals.span,
        });
    };
    let TokenKind::Literal(raw) = &value_token.kind else {
        return Err(ValidationError {
            message: format!("`{key}` in #[compat(...)] must be a string literal"),
            span: value_token.span,
        });
    };
    let Some(value) = unquote_string(raw) else {
        return Err(ValidationError {
            message: format!("`{key}` in #[compat(...)] must be a string literal"),
            span: value_token.span,
        });
    };
    record_field(key, &value, key_token.span, value_token.span, seen)?;
    consume_separator(tokens, cursor + 3)
}

fn record_field<S: Copy>(
    key: &str,
    value: &str,
    key_span: S,
    value_span: S,
    seen: &mut SeenFields,
) -> Result<(), ValidationError<S>> {
    match key {
        "reason" => {
            mark_once(&mut seen.reason, key, key_span)?;
            require_non_empty(key, value, value_span)
        }
        "remove_when" => {
            mark_once(&mut seen.remove_when, key, key_span)?;
            require_non_empty(key, value, value_span)
        }
        "issue" => {
            mark_once(&mut seen.issue, key, key_span)?;
            if !is_valid_issue_id(value) {
                return Err(ValidationError {
                    message: "`issue` in #[compat(...)] must match `TEAM-123` (e.g. `AXL-42`)"
                        .to_owned(),
                    span: value_span,
                });
            }
            Ok(())
        }
        unknown => Err(ValidationError {
            message: format!(
                "unknown argument `{unknown}` in #[compat(...)]; expected `reason`, `remove_when`, or `issue`"
            ),
            span: key_span,
        }),
    }
}

fn mark_once<S: Copy>(slot: &mut bool, key: &str, span: S) -> Result<(), ValidationError<S>> {
    if *slot {
        return Err(ValidationError {
            message: format!("duplicate `{key}` argument in #[compat(...)]"),
            span,
        });
    }
    *slot = true;
    Ok(())
}

fn require_non_empty<S: Copy>(key: &str, value: &str, span: S) -> Result<(), ValidationError<S>> {
    if value.trim().is_empty() {
        return Err(ValidationError {
            message: format!("`{key}` in #[compat(...)] must not be empty"),
            span,
        });
    }
    Ok(())
}

fn consume_separator<S: Copy>(
    tokens: &[ArgToken<S>],
    next: usize,
) -> Result<usize, ValidationError<S>> {
    let Some(separator) = tokens.get(next) else {
        return Ok(next);
    };
    if separator.kind != TokenKind::Comma {
        return Err(ValidationError {
            message: "expected `,` between #[compat(...)] arguments".to_owned(),
            span: separator.span,
        });
    }
    Ok(next + 1)
}

/// Extracts the text of a standard `"..."` or raw `r#"..."#` Rust string literal.
pub(crate) fn unquote_string(raw: &str) -> Option<String> {
    if let Some(rest) = raw.strip_prefix('r') {
        let hashes = rest.bytes().take_while(|byte| *byte == b'#').count();
        let after_hashes = rest.get(hashes..)?;
        let body_and_tail = after_hashes.strip_prefix('"')?;
        let closing = format!("\"{}", "#".repeat(hashes));
        let body = body_and_tail.strip_suffix(&closing)?;
        return Some(body.to_owned());
    }
    let inner = raw.strip_prefix('"')?.strip_suffix('"')?;
    unescape_quoted(inner)
}

fn unescape_quoted(inner: &str) -> Option<String> {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next()? {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            '\'' => out.push('\''),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            '\n' | '\r' => {
                skip_line_continuation(&mut chars);
            }
            'x' => out.push(unescape_hex(&mut chars)?),
            'u' => out.push(unescape_unicode(&mut chars)?),
            _ => return None,
        }
    }
    Some(out)
}

fn skip_line_continuation(chars: &mut std::str::Chars<'_>) {
    let remaining = chars.as_str().trim_start_matches([' ', '\t', '\r', '\n']);
    *chars = remaining.chars();
}

fn unescape_hex(chars: &mut std::str::Chars<'_>) -> Option<char> {
    let prefix = chars.as_str().get(..HEX_DIGITS)?;
    let byte = u8::from_str_radix(prefix, 16).ok()?;
    for _ in 0..HEX_DIGITS {
        chars.next();
    }
    Some(char::from(byte))
}

fn unescape_unicode(chars: &mut std::str::Chars<'_>) -> Option<char> {
    if chars.next()? != '{' {
        return None;
    }
    let rest = chars.as_str();
    let end = rest.find('}')?;
    let hex = rest.get(..end)?;
    let code = u32::from_str_radix(hex, 16).ok()?;
    let decoded = char::from_u32(code)?;
    let after = rest.get(end + 1..)?;
    *chars = after.chars();
    Some(decoded)
}

/// Whether `value` matches `PREFIX-123` (uppercase alphanumeric key and positive integer).
pub(crate) fn is_valid_issue_id(value: &str) -> bool {
    let Some((prefix, number)) = value.split_once('-') else {
        return false;
    };
    let mut prefix_chars = prefix.chars();
    let Some(first) = prefix_chars.next() else {
        return false;
    };
    if !first.is_ascii_uppercase()
        || !prefix_chars.all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
    {
        return false;
    }
    let mut digits = number.chars();
    let Some(first_digit) = digits.next() else {
        return false;
    };
    first_digit.is_ascii_digit() && first_digit != '0' && digits.all(|ch| ch.is_ascii_digit())
}

#[cfg(test)]
#[path = "../../../tests/shared/attributes/src/parse.rs"]
mod tests;
