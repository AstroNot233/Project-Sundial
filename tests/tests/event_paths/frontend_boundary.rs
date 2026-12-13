//! Core exposes only the desktop facade, the brand and the host bootstrap seam.

use std::fs;
use std::path::Path;

use proc_macro2::{Span, TokenStream, TokenTree};
use syn::{
    Attribute, Item, ItemExternCrate, ItemUse, Macro, Meta, Path as RustPath, UseTree, Visibility,
    visit::Visit,
};

const CORE: &str = "axlauncher_core";
const CORE_LIB: &str = include_str!("../../../backend/core/src/lib.rs");
const DOWNLOAD_CONTRACT: &str = include_str!("../../../backend/core/src/downloads/contract.rs");
const FRONTEND_PANEL: &str = include_str!("../../../frontend/app/src/panel.rs");
const FRONTEND_SHELL: &str = include_str!("../../../frontend/app/src/panel/shell.rs");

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
fn core_has_no_public_passthrough_to_owners_or_workers() {
    let root = syn::parse_file(CORE_LIB).unwrap();
    let mut exports = Vec::new();
    for item in root.items {
        match item {
            Item::Mod(module) if matches!(module.vis, Visibility::Public(_)) => {
                exports.push(module.ident.to_string());
            }
            Item::Const(constant) if matches!(constant.vis, Visibility::Public(_)) => {
                exports.push(constant.ident.to_string());
            }
            Item::Mod(module) => assert!(matches!(module.vis, Visibility::Inherited)),
            _ => panic!("unexpected Core root declaration"),
        }
    }
    exports.sort_unstable();
    assert_eq!(exports, ["BRAND_NAME", "desktop", "host_bootstrap"]);
}

fn dev_only(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let Meta::List(list) = &attribute.meta else {
            return false;
        };
        if !list.path.is_ident("cfg") {
            return false;
        }
        let Ok(Meta::NameValue(condition)) = syn::parse2::<Meta>(list.tokens.clone()) else {
            return false;
        };
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(value),
            ..
        }) = condition.value
        else {
            return false;
        };
        condition.path.is_ident("feature") && value.value() == "dev-tools"
    })
}

#[test]
fn the_debug_route_and_download_port_require_dev_tools() {
    for (source, names) in [
        (DOWNLOAD_CONTRACT, &["debug"][..]),
        (FRONTEND_PANEL, &["download_debug", "content_debug"][..]),
    ] {
        let file = syn::parse_file(source).unwrap();
        for name in names {
            let module = file.items.iter().find_map(|item| match item {
                Item::Mod(module) if module.ident == *name => Some(module),
                _ => None,
            });
            assert!(
                module.is_some_and(|module| dev_only(&module.attrs)),
                "{name}"
            );
        }
    }
    let file = syn::parse_file(FRONTEND_SHELL).unwrap();
    let page = file.items.iter().find_map(|item| match item {
        Item::Enum(page) if page.ident == "Page" => Some(page),
        _ => None,
    });
    let page = page.expect("frontend navigation routes");
    let debug = page.variants.iter().find(|route| route.ident == "Debug");
    assert!(debug.is_some_and(|route| dev_only(&route.attrs)));
    for name in ["Downloads", "InstanceContent"] {
        let route = page.variants.iter().find(|route| route.ident == name);
        assert!(route.is_some_and(|route| route.attrs.is_empty()), "{name}");
    }
}

#[test]
fn frontend_production_uses_only_the_desktop_facade_and_brand() {
    let frontend = Path::new(env!("CARGO_MANIFEST_DIR")).join("../frontend");
    let mut violations = Vec::new();
    for directory in ["app/src", "lab/src"] {
        let root = frontend.join(directory);
        check(&root, &root, &mut violations);
    }
    violations.sort_unstable();
    assert!(
        violations.is_empty(),
        "frontend core bypasses:\n{}",
        violations.join("\n")
    );
}

#[test]
fn policy_rejects_core_aliases_host_bootstrap_imports_and_macro_bypasses() {
    let file = syn::parse_file(
        r"
        use axlauncher_core as core;
        extern crate axlauncher_core as other;
        use {axlauncher_core::{desktop as desktop_api, BRAND_NAME, host_bootstrap as boot}};
        fn valid() { ::axlauncher_core::desktop::start(); }
        fn invalid() { ::axlauncher_core::host_bootstrap::start(); }
        macro_rules! bypass { () => { axlauncher_core::host_bootstrap } }
        ",
    )
    .unwrap();
    let mut boundary = Boundary::default();
    boundary.visit_file(&file);
    assert_eq!(boundary.violations, [2, 3, 4, 6, 7]);
}
