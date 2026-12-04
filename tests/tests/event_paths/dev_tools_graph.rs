//! Cargo's feature graph enables dev-tools only through explicit desktop opt-in.

use super::{platform_dependency, workspace};

#[test]
fn dev_tools_are_only_enabled_by_explicit_desktop_opt_in() {
    for package in workspace().packages {
        let forwarded = match package.name.as_str() {
            "axlauncher_core" => Some(&[][..]),
            "axlauncher_frontend" => Some(&["axlauncher_core/dev-tools"][..]),
            "axlauncher_host" => Some(&["axlauncher_frontend/dev-tools"][..]),
            platform if platform_dependency(platform).is_some() => {
                Some(&["axlauncher_host/dev-tools"][..])
            }
            _ => None,
        };
        assert_eq!(
            package
                .features
                .get("dev-tools")
                .map(|features| features.iter().map(String::as_str).collect::<Vec<_>>()),
            forwarded.map(<[_]>::to_vec),
            "{} must forward the opt-in only to its immediate desktop dependency",
            package.name
        );
        for (name, enabled) in package
            .features
            .iter()
            .filter(|(name, _)| *name != "dev-tools")
        {
            assert!(
                enabled
                    .iter()
                    .all(|feature| !feature.ends_with("dev-tools")),
                "{} enables dev-tools via {name}",
                package.name
            );
        }
        assert!(
            package
                .dependencies
                .iter()
                .all(|dependency| !dependency.features.iter().any(|name| name == "dev-tools")),
            "{} enables dev-tools unconditionally on a dependency",
            package.name
        );
    }
}
