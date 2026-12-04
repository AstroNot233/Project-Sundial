// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use syn::{Arm, Attribute, Expr, Lit, Meta, Pat};

/// Word tokens in AST item/field/variant names that indicate compatibility code.
pub(super) const COMPAT_WORDS: [&str; 7] = [
    "compat",
    "legacy",
    "migrate",
    "migrated",
    "migration",
    "historical",
    "deprecated",
];

/// Upstream proper nouns for the active third-party "Legacy Fabric" mod loader.
pub(super) const UPSTREAM_PRODUCT_NAMES: [&str; 3] =
    ["LegacyFabric", "legacy_fabric", "LEGACY_FABRIC_META"];

pub(super) fn is_compat_name(attr: &Attribute) -> bool {
    attr.path()
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "compat")
}

pub(super) fn is_compat_scope_attr(attr: &Attribute) -> bool {
    attr.path()
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "compat_scope")
}

pub(super) fn validate_compat_meta(attr: &Attribute) -> Result<(), &'static str> {
    let valid_prefix = attr.path().is_ident("compat")
        || (attr.path().segments.len() == 2
            && attr.path().segments[0].ident == "axlauncher_attributes"
            && attr.path().segments[1].ident == "compat");
    if !valid_prefix {
        return Err("use `#[compat(...)]` or `#[axlauncher_attributes::compat(...)]`");
    }
    let Meta::List(_) = &attr.meta else {
        return Err("#[compat] requires `(reason = \"...\", remove_when = \"...\")`");
    };
    let mut reason = false;
    let mut remove_when = false;
    attr.parse_nested_meta(|meta| {
        let value = meta.value()?;
        let Lit::Str(text) = value.parse()? else {
            return Err(meta.error("expected string literal"));
        };
        if text.value().trim().is_empty() {
            return Err(meta.error("metadata string must not be empty"));
        }
        if meta.path.is_ident("reason") {
            reason = true;
        } else if meta.path.is_ident("remove_when") {
            remove_when = true;
        } else if !meta.path.is_ident("issue") {
            return Err(meta.error("unexpected #[compat] key"));
        }
        Ok(())
    })
    .map_err(|_| "invalid #[compat(...)] arguments")?;
    if !reason || !remove_when {
        return Err("#[compat(...)] requires non-empty `reason` and `remove_when`");
    }
    Ok(())
}

pub(super) fn has_serde_alias(attr: &Attribute) -> bool {
    let mut found = false;
    let parsed = attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("alias") {
            found = true;
        }
        if meta.input.peek(syn::Token![=]) {
            let _: syn::Expr = meta.value()?.parse()?;
        } else if meta.input.peek(syn::token::Paren) {
            let content;
            syn::parenthesized!(content in meta.input);
            let _: proc_macro2::TokenStream = content.parse()?;
        }
        Ok(())
    });
    if parsed.is_err() {
        return found;
    }
    found
}

pub(super) fn is_schema_version_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Field(field) => {
            matches!(&field.member, syn::Member::Named(ident) if ident == "schema_version")
        }
        Expr::Path(path) => path.path.is_ident("schema_version"),
        _ => false,
    }
}

pub(super) fn is_historical_schema_arm(arm: &Arm) -> bool {
    matches!(&arm.pat, Pat::Range(_) | Pat::Lit(_)) && !is_err_expr(&arm.body)
}

fn is_err_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Call(call) => matches!(&*call.func, Expr::Path(path) if path.path.is_ident("Err")),
        Expr::Return(ret) => ret.expr.as_deref().is_some_and(is_err_expr),
        Expr::Block(block) => block
            .block
            .stmts
            .last()
            .is_some_and(|stmt| matches!(stmt, syn::Stmt::Expr(inner, _) if is_err_expr(inner))),
        _ => false,
    }
}

pub(super) fn split_words(identifier: &str) -> Vec<String> {
    identifier
        .trim_start_matches("r#")
        .split('_')
        .flat_map(split_camel_segment)
        .collect()
}

fn split_camel_segment(segment: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = segment.chars().collect();
    for (index, &ch) in chars.iter().enumerate() {
        let prev_lower = index > 0 && chars[index - 1].is_ascii_lowercase();
        let next_lower = chars.get(index + 1).is_some_and(char::is_ascii_lowercase);
        if !current.is_empty()
            && ch.is_ascii_uppercase()
            && (prev_lower || (index > 1 && next_lower))
        {
            words.push(std::mem::take(&mut current).to_ascii_lowercase());
        }
        current.push(ch);
    }
    if !current.is_empty() {
        words.push(current.to_ascii_lowercase());
    }
    words
}
