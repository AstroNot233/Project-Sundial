use super::*;

#[test]
fn every_worker_kind_maps_to_an_allowlisted_log_module() {
    let cases = [
        ("downloads", "downloads"),
        ("accounts", "accounts"),
        ("java-discovery", "java"),
        ("instance-settings", "settings"),
        ("install", "install"),
        ("modrinth", "content"),
    ];

    for (kind, module) in cases {
        assert_eq!(module_for_kind(kind), Some(module));
    }
    assert_eq!(module_for_kind("unknown"), None);
}
