use serde_json::json;

use super::*;

#[test]
fn v1_wire_accepts_only_public_catalog_operations() {
    for command in [
        json!({"V2": {"Project": "sodium"}}),
        json!({"V1": {"User": null}}),
        json!({"V1": {"Get": "https://example.invalid"}}),
        json!({"V1": {"Search": {"query": "", "offset": 0, "limit": 10, "token": "ignored"}}}),
    ] {
        assert!(serde_json::from_value::<Command>(command).is_err());
    }
    let Command::V1(decoded) =
        serde_json::from_value(json!({"V1": {"Search": {"query": "", "offset": 0, "limit": 101}}}))
            .unwrap();
    assert!(matches!(decoded, Operation::Search(_)));
    assert_eq!(decoded.validate(), Err(CatalogError::InvalidRequest));
}
