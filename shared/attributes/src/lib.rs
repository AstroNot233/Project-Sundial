// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Compile-time markers for tracked compatibility branches.
//!
//! Every compatibility branch in production code must carry
//! `#[compat(reason = "...", remove_when = "...")]` (with an optional
//! `issue = "AXL-123"` link), either directly on an isolated item or on a
//! `struct` field, `enum` variant, or `match` arm inside `#[compat_scope]`.

mod parse;
mod scope;

use proc_macro::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};

/// Marks an item as a compatibility branch tracked by the CI ratchet.
#[proc_macro_attribute]
pub fn compat(attr: TokenStream, item: TokenStream) -> TokenStream {
    let tokens = scope::collect_tokens(attr);
    if let Err(error) = parse::validate_args(&tokens, Span::call_site()) {
        return prepend_errors([compile_error(&error.message, error.span)], item);
    }
    item
}

/// Strips and validates inner `#[compat(...)]` attributes on fields, variants, and `match` arms.
///
/// Place `#[compat_scope]` above `#[derive(...)]` when annotating `struct` fields or `enum`
/// variants so inner markers are validated and removed before derive expansion.
#[proc_macro_attribute]
pub fn compat_scope(attr: TokenStream, item: TokenStream) -> TokenStream {
    if !attr.is_empty() {
        let error = compile_error(
            "#[compat_scope] does not accept arguments; put metadata on inner #[compat(...)] markers",
            Span::call_site(),
        );
        return prepend_errors([error], item);
    }
    let outcome = scope::rewrite_item(item);
    if outcome.errors.is_empty() {
        return outcome.stream;
    }
    let errors = outcome
        .errors
        .into_iter()
        .map(|error| compile_error(&error.message, error.span));
    prepend_errors(errors, outcome.stream)
}

pub(crate) fn compile_error(message: &str, span: Span) -> TokenStream {
    let mut literal = Literal::string(message);
    literal.set_span(span);
    let mut args = Group::new(
        Delimiter::Parenthesis,
        TokenStream::from(TokenTree::Literal(literal)),
    );
    args.set_span(span);
    let mut bang = Punct::new('!', Spacing::Alone);
    bang.set_span(span);
    let mut semicolon = Punct::new(';', Spacing::Alone);
    semicolon.set_span(span);
    TokenStream::from_iter([
        colon(span, Spacing::Joint),
        colon(span, Spacing::Alone),
        TokenTree::Ident(Ident::new("core", span)),
        colon(span, Spacing::Joint),
        colon(span, Spacing::Alone),
        TokenTree::Ident(Ident::new("compile_error", span)),
        TokenTree::Punct(bang),
        TokenTree::Group(args),
        TokenTree::Punct(semicolon),
    ])
}

fn colon(span: Span, spacing: Spacing) -> TokenTree {
    let mut punct = Punct::new(':', spacing);
    punct.set_span(span);
    TokenTree::Punct(punct)
}

fn prepend_errors(errors: impl IntoIterator<Item = TokenStream>, item: TokenStream) -> TokenStream {
    let mut combined = TokenStream::new();
    for error in errors {
        combined.extend(error);
    }
    combined.extend(item);
    combined
}
