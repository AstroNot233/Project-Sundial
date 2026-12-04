// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Recursive token walker for `#[compat_scope]`.

use proc_macro::{Delimiter, Group, Spacing, Span, TokenStream, TokenTree};

use crate::parse::{ArgToken, TokenKind, ValidationError, validate_args};

pub(crate) struct ScopeOutcome {
    pub(crate) stream: TokenStream,
    pub(crate) errors: Vec<ValidationError<Span>>,
}

/// Converts a `proc_macro::TokenStream` into flat `ArgToken` entries for argument validation.
pub(crate) fn collect_tokens(stream: TokenStream) -> Vec<ArgToken<Span>> {
    stream
        .into_iter()
        .map(|tree| match tree {
            TokenTree::Ident(ident) => ArgToken {
                kind: TokenKind::Ident(ident.to_string()),
                span: ident.span(),
            },
            TokenTree::Punct(punct)
                if punct.as_char() == '=' && punct.spacing() == Spacing::Alone =>
            {
                ArgToken {
                    kind: TokenKind::Equals,
                    span: punct.span(),
                }
            }
            TokenTree::Punct(punct) if punct.as_char() == ',' => ArgToken {
                kind: TokenKind::Comma,
                span: punct.span(),
            },
            TokenTree::Literal(literal) => ArgToken {
                kind: TokenKind::Literal(literal.to_string()),
                span: literal.span(),
            },
            other => ArgToken {
                span: other.span(),
                kind: TokenKind::Other(other.to_string()),
            },
        })
        .collect()
}

/// Validates and strips every inner `#[compat(...)]` marker inside an item annotated with
/// `#[compat_scope]`.
pub(crate) fn rewrite_item(item: TokenStream) -> ScopeOutcome {
    let mut errors = Vec::new();
    let mut count = 0usize;
    let stream = rewrite_stream(item, &mut count, &mut errors);
    if count == 0 && errors.is_empty() {
        errors.push(ValidationError {
            message:
                "#[compat_scope] encloses no #[compat(...)] attributes; remove #[compat_scope]"
                    .to_owned(),
            span: Span::call_site(),
        });
    }
    ScopeOutcome { stream, errors }
}

fn rewrite_stream(
    stream: TokenStream,
    count: &mut usize,
    errors: &mut Vec<ValidationError<Span>>,
) -> TokenStream {
    let trees: Vec<TokenTree> = stream.into_iter().collect();
    let mut output = Vec::with_capacity(trees.len());
    let mut index = 0;
    while index < trees.len() {
        if strip_compat_attribute(&trees, index, count, errors) {
            index += 2;
            continue;
        }
        if let Some(consumed) = copy_macro_tokens(&trees, index, &mut output) {
            index += consumed;
            continue;
        }
        if let Some(tree) = trees.get(index) {
            output.push(rewrite_tree(tree.clone(), count, errors));
        }
        index += 1;
    }
    TokenStream::from_iter(output)
}

fn copy_macro_tokens(
    trees: &[TokenTree],
    index: usize,
    output: &mut Vec<TokenTree>,
) -> Option<usize> {
    let prev = index.checked_sub(1).and_then(|pos| trees.get(pos))?;
    if !matches!(prev, TokenTree::Ident(_)) {
        return None;
    }
    let bang = trees.get(index)?;
    if !matches!(
        bang,
        TokenTree::Punct(punct) if punct.as_char() == '!' && punct.spacing() == Spacing::Alone
    ) {
        return None;
    }
    if is_ident(Some(prev), "macro_rules")
        && let (Some(name @ TokenTree::Ident(_)), Some(body @ TokenTree::Group(_))) =
            (trees.get(index + 1), trees.get(index + 2))
    {
        output.extend([bang.clone(), name.clone(), body.clone()]);
        return Some(3);
    }
    let body = trees.get(index + 1)?;
    if !matches!(body, TokenTree::Group(_)) {
        return None;
    }
    output.extend([bang.clone(), body.clone()]);
    Some(2)
}

fn strip_compat_attribute(
    trees: &[TokenTree],
    index: usize,
    count: &mut usize,
    errors: &mut Vec<ValidationError<Span>>,
) -> bool {
    let Some(bracket) = outer_attribute_group(trees, index) else {
        return false;
    };
    let Some(result) = inspect_compat_attribute(bracket) else {
        return false;
    };
    *count += 1;
    if let Err(error) = result {
        errors.push(error);
    }
    true
}

fn rewrite_tree(
    tree: TokenTree,
    count: &mut usize,
    errors: &mut Vec<ValidationError<Span>>,
) -> TokenTree {
    match tree {
        TokenTree::Group(group) => {
            let rewritten = rewrite_stream(group.stream(), count, errors);
            let mut rebuilt = Group::new(group.delimiter(), rewritten);
            rebuilt.set_span(group.span());
            TokenTree::Group(rebuilt)
        }
        other => other,
    }
}

fn outer_attribute_group(trees: &[TokenTree], index: usize) -> Option<&Group> {
    let TokenTree::Punct(hash) = trees.get(index)? else {
        return None;
    };
    if hash.as_char() != '#' || hash.spacing() != Spacing::Alone {
        return None;
    }
    let TokenTree::Group(group) = trees.get(index + 1)? else {
        return None;
    };
    (group.delimiter() == Delimiter::Bracket).then_some(group)
}

/// Validation outcome when `[...]` names `compat(...)` or `axlauncher_attributes::compat(...)`.
fn inspect_compat_attribute(bracket: &Group) -> Option<Result<(), ValidationError<Span>>> {
    let inner: Vec<TokenTree> = bracket.stream().into_iter().collect();
    let tail_index = match_compat_path(&inner)?;
    match inner.get(tail_index..) {
        Some([TokenTree::Group(parens)]) if parens.delimiter() == Delimiter::Parenthesis => {
            let args = collect_tokens(parens.stream());
            Some(validate_args(&args, parens.span()))
        }
        _ => Some(Err(ValidationError {
            message:
                "#[compat(...)] requires parenthesized `reason = \"...\", remove_when = \"...\"` arguments"
                    .to_owned(),
            span: bracket.span(),
        })),
    }
}

fn match_compat_path(tokens: &[TokenTree]) -> Option<usize> {
    if is_ident(tokens.first(), "compat") {
        return Some(1);
    }
    let start = if has_double_colon(tokens, 0) { 2 } else { 0 };
    if is_ident(tokens.get(start), "axlauncher_attributes")
        && has_double_colon(tokens, start + 1)
        && is_ident(tokens.get(start + 3), "compat")
    {
        return Some(start + 4);
    }
    None
}

fn is_ident(tree: Option<&TokenTree>, expected: &str) -> bool {
    matches!(tree, Some(TokenTree::Ident(ident)) if ident.to_string() == expected)
}

fn has_double_colon(tokens: &[TokenTree], start: usize) -> bool {
    matches!(
        (tokens.get(start), tokens.get(start + 1)),
        (Some(TokenTree::Punct(first)), Some(TokenTree::Punct(second)))
            if first.as_char() == ':'
                && first.spacing() == Spacing::Joint
                && second.as_char() == ':'
                && second.spacing() == Spacing::Alone
    )
}
