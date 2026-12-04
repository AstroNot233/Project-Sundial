//! Phase 3C restricts the frontend's core imports outside Phase 4 debug code.

use std::fs;
use std::path::Path;

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::{ItemExternCrate, ItemUse, Macro, Path as RustPath, UseTree, visit::Visit};

const CORE: &str = "axlauncher_core";
const EXCEPTIONS: &[&str] = &[
    "panel/downloads/diagnostics.rs",
    "panel/downloads/diagnostics/batch.rs",
    "panel/downloads/diagnostics/batch/run.rs",
];

#[derive(Default)]
struct Boundary {
    violations: Vec<usize>,
}

impl Boundary {
    fn reject(&mut self, span: Span) {
        self.violations.push(span.start().line);
    }

    fn imports(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) if path.ident == CORE => self.core_imports(&path.tree),
            UseTree::Name(name) if name.ident == CORE => self.reject(name.ident.span()),
            UseTree::Rename(rename) if rename.ident == CORE => self.reject(rename.ident.span()),
            UseTree::Group(group) => group.items.iter().for_each(|item| self.imports(item)),
            _ => {}
        }
    }

    fn core_imports(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) if path.ident == "desktop" => {}
            UseTree::Name(name) if name.ident == "BRAND_NAME" || name.ident == "desktop" => {}
            UseTree::Rename(rename)
                if rename.ident == "BRAND_NAME" || rename.ident == "desktop" => {}
            UseTree::Group(group) => group.items.iter().for_each(|item| self.core_imports(item)),
            other => {
                use syn::spanned::Spanned as _;
                self.reject(other.span());
            }
        }
    }

    fn macro_tokens(&mut self, tokens: TokenStream) {
        for token in tokens {
            self.macro_token(token);
        }
    }

    fn macro_token(&mut self, token: TokenTree) {
        match token {
            TokenTree::Group(group) => self.macro_tokens(group.stream()),
            TokenTree::Ident(ident) if ident == CORE => self.reject(ident.span()),
            _ => {}
        }
    }
}

impl<'ast> Visit<'ast> for Boundary {
    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        self.imports(&item.tree);
    }

    fn visit_item_extern_crate(&mut self, item: &'ast ItemExternCrate) {
        if item.ident == CORE {
            self.reject(item.ident.span());
        }
    }

    fn visit_path(&mut self, path: &'ast RustPath) {
        let mut segments = path.segments.iter();
        if let Some(root) = segments.next()
            && root.ident == CORE
            && !segments
                .next()
                .is_some_and(|part| part.ident == "desktop" || part.ident == "BRAND_NAME")
        {
            self.reject(root.ident.span());
        }
        syn::visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, node: &'ast Macro) {
        self.visit_path(&node.path);
        self.macro_tokens(node.tokens.clone());
    }
}

fn check(root: &Path, directory: &Path, violations: &mut Vec<String>) {
    for entry in fs::read_dir(directory).expect("frontend source directory") {
        let path = entry.expect("frontend source entry").path();
        if path.is_dir() {
            check(root, &path, violations);
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if EXCEPTIONS.contains(&relative.as_str()) {
            continue;
        }
        let source = fs::read_to_string(&path).expect("read Rust source");
        let file = syn::parse_file(&source).unwrap_or_else(|error| panic!("{relative}: {error}"));
        let mut boundary = Boundary::default();
        boundary.visit_file(&file);
        violations.extend(
            boundary
                .violations
                .into_iter()
                .map(|line| format!("{relative}:{line}")),
        );
    }
}

#[test]
fn frontend_production_uses_only_the_desktop_facade_and_brand() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/frontend/src");
    let mut violations = Vec::new();
    check(&root, &root, &mut violations);
    violations.sort_unstable();
    assert!(
        violations.is_empty(),
        "frontend core bypasses:\n{}",
        violations.join("\n")
    );
}

#[test]
fn policy_rejects_core_aliases_nested_owner_imports_and_macro_bypasses() {
    let file = syn::parse_file(
        r"
        use axlauncher_core as core;
        extern crate axlauncher_core as other;
        use {axlauncher_core::{desktop as desktop_api, BRAND_NAME, state as owner}};
        fn valid() { ::axlauncher_core::desktop::start(); }
        fn invalid() { ::axlauncher_core::storage::load(); }
        macro_rules! bypass { () => { axlauncher_core::event } }
        ",
    )
    .unwrap();
    let mut boundary = Boundary::default();
    boundary.visit_file(&file);
    assert_eq!(boundary.violations, [2, 3, 4, 6, 7]);
}
