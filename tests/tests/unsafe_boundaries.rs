use std::fs;
use std::path::Path;

use syn::visit::{self, Visit};
use syn::{Attribute, Safety, Signature};

const NATIVE: &str = "backend/workers/host/src/native.rs";
const EXPORTS: &[(&str, &str)] = &[
    (
        "backend/workers/accounts/src/worker.rs",
        "axlauncher_accounts_v1",
    ),
    (
        "backend/workers/download/src/worker.rs",
        "axlauncher_downloads_v1",
    ),
    (
        "backend/workers/java_discovery/src/worker.rs",
        "axlauncher_java_discovery_v1",
    ),
    (
        "backend/workers/instance_settings/src/worker.rs",
        "axlauncher_instance_settings_v1",
    ),
    (
        "backend/workers/installation/src/worker.rs",
        "axlauncher_install_v1",
    ),
    (
        "backend/workers/modrinth/src/worker.rs",
        "axlauncher_modrinth_v1",
    ),
];

#[test]
fn unsafe_is_local_to_the_embedded_library_boundary() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for directory in [
        "backend",
        "frontend",
        "host/linux",
        "host/macos",
        "host/windows",
        "shared",
        "tools",
    ] {
        scan(root, &root.join(directory));
    }
}

#[test]
#[should_panic(expected = "unexpected unsafe signature")]
fn rejects_an_unsafe_function_signature() {
    let syntax = syn::parse_file("unsafe fn forbidden() {}").unwrap();
    Boundary {
        file: "fixture.rs",
        function: None,
    }
    .visit_file(&syntax);
}

fn scan(root: &Path, directory: &Path) {
    for entry in fs::read_dir(directory).unwrap().map(Result::unwrap) {
        if ["node_modules", "target", ".git"]
            .iter()
            .any(|name| entry.file_name() == *name)
        {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            scan(root, &path);
        } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "rs") {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let syntax = syn::parse_file(&fs::read_to_string(&path).unwrap()).unwrap();
            let mut boundary = Boundary {
                file: &relative,
                function: None,
            };
            boundary.visit_file(&syntax);
        }
    }
}

struct Boundary<'a> {
    file: &'a str,
    function: Option<String>,
}

impl Boundary<'_> {
    fn permits_export(&self) -> bool {
        self.function
            .as_deref()
            .is_some_and(|function| EXPORTS.contains(&(self.file, function)))
    }

    fn permits_loading(&self) -> bool {
        self.file == NATIVE && self.function.as_deref() == Some("invoke")
    }

    fn permits_containment(&self) -> bool {
        matches!(
            (self.file, self.function.as_deref()),
            (
                "backend/workers/host/src/process/unix.rs",
                Some("leader_exited" | "terminate_group" | "group_empty")
            ) | (
                "backend/workers/host/src/process/windows.rs",
                Some("new" | "attach" | "terminate" | "empty")
            ) | (
                "backend/owners/launch/src/process/tree/windows.rs",
                Some("new" | "attach" | "terminate" | "process_ids")
            ) | (
                "backend/owners/game_window/src/windows.rs",
                Some("visible_windows" | "collect" | "describe" | "request_close")
            ) | (
                "backend/owners/game_window/src/macos.rs",
                Some("visible_windows")
            )
        )
    }
}

impl<'ast> Visit<'ast> for Boundary<'_> {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let previous = self.function.replace(item.sig.ident.to_string());
        visit::visit_item_fn(self, item);
        self.function = previous;
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        let previous = self.function.replace(item.sig.ident.to_string());
        visit::visit_impl_item_fn(self, item);
        self.function = previous;
    }

    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        let syn::Meta::List(list) = &attribute.meta else {
            return;
        };
        let arguments = list.tokens.to_string();
        if ["allow", "expect", "cfg_attr"]
            .iter()
            .any(|name| list.path.is_ident(name))
            && arguments.contains("unsafe_code")
        {
            assert!(
                self.permits_loading() || self.permits_export() || self.permits_containment(),
                "unsafe lint override in {}",
                self.file
            );
        }
        if list.path.is_ident("unsafe") {
            assert!(
                self.permits_export() && arguments == "no_mangle",
                "unsafe attribute in {}",
                self.file
            );
        }
    }

    fn visit_signature(&mut self, signature: &'ast Signature) {
        assert!(
            !matches!(signature.safety, Safety::Unsafe(_)),
            "unexpected unsafe signature in {}",
            self.file
        );
        visit::visit_signature(self, signature);
    }

    fn visit_expr_unsafe(&mut self, expression: &'ast syn::ExprUnsafe) {
        assert!(
            self.permits_loading() || self.permits_containment(),
            "unexpected unsafe block in {}",
            self.file
        );
        visit::visit_expr_unsafe(self, expression);
    }
}
