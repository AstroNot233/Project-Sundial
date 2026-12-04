// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{
    Arm, Attribute, ExprMatch, Field, ImplItemFn, ItemConst, ItemEnum, ItemFn, ItemImpl, ItemMod,
    ItemStatic, ItemStruct, ItemType, UseRename, Variant,
};

use super::rules::{
    COMPAT_WORDS, UPSTREAM_PRODUCT_NAMES, has_serde_alias, is_compat_name, is_compat_scope_attr,
    is_historical_schema_arm, is_schema_version_expr, split_words, validate_compat_meta,
};

const ATTRIBUTES_CRATE_DIR: &str = "shared/attributes/";
const SELF_TEST_FILE: &str = "tests/tests/external_formats.rs";

pub(crate) fn audit_snippet(file: &str, source: &str, in_tests: bool) -> Vec<String> {
    let syntax = syn::parse_file(source).expect("parse Rust file");
    let mut auditor = Auditor {
        file,
        in_tests,
        in_attributes_crate: file.starts_with(ATTRIBUTES_CRATE_DIR),
        compat_depth: 0,
        scope_depth: 0,
        offences: Vec::new(),
    };
    auditor.visit_file(&syntax);
    auditor.offences
}

struct Auditor<'a> {
    file: &'a str,
    in_tests: bool,
    in_attributes_crate: bool,
    compat_depth: usize,
    scope_depth: usize,
    offences: Vec<String>,
}

impl Auditor<'_> {
    fn record(&mut self, span: proc_macro2::Span, message: impl Into<String>) {
        let line = span.start().line;
        self.offences
            .push(format!("{}:{line}: {}", self.file, message.into()));
    }

    fn enter_item(&mut self, attrs: &[Attribute], ident: Option<&syn::Ident>) -> (bool, bool) {
        let has_compat = self.inspect_attrs(attrs, true);
        let has_scope = attrs.iter().any(is_compat_scope_attr);
        if has_compat {
            self.compat_depth += 1;
        }
        if has_scope {
            self.scope_depth += 1;
        }
        if !self.in_tests
            && !self.in_attributes_crate
            && self.compat_depth == 0
            && let Some(ident) = ident
        {
            self.check_ident(ident);
        }
        (has_compat, has_scope)
    }

    fn leave_item(&mut self, entered: (bool, bool)) {
        if entered.0 {
            self.compat_depth -= 1;
        }
        if entered.1 {
            self.scope_depth -= 1;
        }
    }

    fn inspect_attrs(&mut self, attrs: &[Attribute], item_or_scoped: bool) -> bool {
        let mut marked = false;
        for attr in attrs.iter().filter(|attr| is_compat_name(attr)) {
            marked = true;
            self.validate_compat_attr(attr, item_or_scoped);
        }
        marked
    }

    fn validate_compat_attr(&mut self, attr: &Attribute, item_or_scoped: bool) {
        if self.in_tests && self.file != SELF_TEST_FILE {
            self.record(attr.span(), "#[compat] is reserved for production code");
        }
        if !item_or_scoped {
            self.record(
                attr.span(),
                "#[compat] on a field, variant, or match arm requires #[compat_scope] on the enclosing item",
            );
        }
        if let Err(reason) = validate_compat_meta(attr) {
            self.record(attr.span(), reason);
        }
    }

    fn check_ident(&mut self, ident: &syn::Ident) {
        let name = ident.to_string();
        if UPSTREAM_PRODUCT_NAMES.contains(&name.as_str()) {
            return;
        }
        if split_words(&name)
            .iter()
            .any(|word| COMPAT_WORDS.contains(&word.as_str()))
        {
            self.record(
                ident.span(),
                format!(
                    "compatibility-named item `{name}` requires #[compat(reason = ..., remove_when = ...)]"
                ),
            );
        }
    }

    fn check_serde_alias(&mut self, attrs: &[Attribute]) {
        if self.in_tests || self.compat_depth > 0 {
            return;
        }
        for attr in attrs
            .iter()
            .filter(|attr| attr.path().is_ident("serde") && has_serde_alias(attr))
        {
            self.record(
                attr.span(),
                "#[serde(alias = ...)] requires #[compat(reason = ..., remove_when = ...)]",
            );
        }
    }

    fn visit_match_arm(&mut self, arm: &Arm, checks_schema: bool) {
        let marked = self.inspect_attrs(&arm.attrs, self.scope_depth > 0);
        if marked {
            self.compat_depth += 1;
        }
        if checks_schema && self.compat_depth == 0 && is_historical_schema_arm(arm) {
            self.record(
                arm.pat.span(),
                "historical schema_version match arm requires #[compat(reason = ..., remove_when = ...)]",
            );
        }
        visit::visit_arm(self, arm);
        if marked {
            self.compat_depth -= 1;
        }
    }
}

impl<'ast> Visit<'ast> for Auditor<'_> {
    fn visit_use_rename(&mut self, node: &'ast UseRename) {
        let original = node.ident.to_string();
        if matches!(original.as_str(), "compat" | "compat_scope") {
            self.record(
                node.span(),
                format!(
                    "do not rename `{original}`; the CI ratchet scans canonical #[compat(...)] markers"
                ),
            );
        }
        visit::visit_use_rename(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        let state = self.enter_item(&node.attrs, Some(&node.sig.ident));
        visit::visit_item_fn(self, node);
        self.leave_item(state);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast ImplItemFn) {
        let state = self.enter_item(&node.attrs, Some(&node.sig.ident));
        visit::visit_impl_item_fn(self, node);
        self.leave_item(state);
    }

    fn visit_item_struct(&mut self, node: &'ast ItemStruct) {
        let state = self.enter_item(&node.attrs, Some(&node.ident));
        visit::visit_item_struct(self, node);
        self.leave_item(state);
    }

    fn visit_item_enum(&mut self, node: &'ast ItemEnum) {
        let state = self.enter_item(&node.attrs, Some(&node.ident));
        visit::visit_item_enum(self, node);
        self.leave_item(state);
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        let state = self.enter_item(&node.attrs, Some(&node.ident));
        if state.0 && node.content.is_none() {
            self.record(
                node.ident.span(),
                "place #[compat(...)] on items inside the module file or use an inline `mod` block",
            );
        }
        visit::visit_item_mod(self, node);
        self.leave_item(state);
    }

    fn visit_item_const(&mut self, node: &'ast ItemConst) {
        let state = self.enter_item(&node.attrs, Some(&node.ident));
        visit::visit_item_const(self, node);
        self.leave_item(state);
    }

    fn visit_item_static(&mut self, node: &'ast ItemStatic) {
        let state = self.enter_item(&node.attrs, Some(&node.ident));
        visit::visit_item_static(self, node);
        self.leave_item(state);
    }

    fn visit_item_impl(&mut self, node: &'ast ItemImpl) {
        let state = self.enter_item(&node.attrs, None);
        visit::visit_item_impl(self, node);
        self.leave_item(state);
    }

    fn visit_item_type(&mut self, node: &'ast ItemType) {
        let state = self.enter_item(&node.attrs, Some(&node.ident));
        visit::visit_item_type(self, node);
        self.leave_item(state);
    }

    fn visit_variant(&mut self, node: &'ast Variant) {
        let marked = self.inspect_attrs(&node.attrs, self.scope_depth > 0);
        if marked {
            self.compat_depth += 1;
        }
        if !self.in_tests && !self.in_attributes_crate && self.compat_depth == 0 {
            self.check_ident(&node.ident);
        }
        self.check_serde_alias(&node.attrs);
        visit::visit_variant(self, node);
        if marked {
            self.compat_depth -= 1;
        }
    }

    fn visit_field(&mut self, node: &'ast Field) {
        let marked = self.inspect_attrs(&node.attrs, self.scope_depth > 0);
        if marked {
            self.compat_depth += 1;
        }
        if !self.in_tests
            && !self.in_attributes_crate
            && self.compat_depth == 0
            && let Some(ident) = &node.ident
        {
            self.check_ident(ident);
        }
        self.check_serde_alias(&node.attrs);
        visit::visit_field(self, node);
        if marked {
            self.compat_depth -= 1;
        }
    }

    fn visit_expr_match(&mut self, node: &'ast ExprMatch) {
        let checks_schema = !self.in_tests && is_schema_version_expr(&node.expr);
        for arm in &node.arms {
            self.visit_match_arm(arm, checks_schema);
        }
        self.visit_expr(&node.expr);
    }
}
