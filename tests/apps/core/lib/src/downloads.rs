use super::*;

#[test]
fn curseforge_transfer_adds_alternate_cdns_and_uses_a_public_route() {
    let edge = "https://edge.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let media = "https://media.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let mediafilez = "https://mediafilez.forgecdn.net/files/1/2/test%20file.jar?token=abc";
    let transfer = Transfer::new(
        Route::Pack(PackOrigins::CurseForge),
        DownloadJob {
            sources: &[edge, media],
            destination: std::path::Path::new("test.jar"),
            sha1: None,
            sha1_alternatives: &[],
            size: Some(3),
            batch: false,
        },
        None,
    )
    .unwrap();
    let wire = serde_json::to_value(&transfer).unwrap();
    assert_eq!(wire["route"], serde_json::json!({ "Pack": "CurseForge" }));
    let decoded: Transfer = serde_json::from_value(wire).unwrap();
    assert_eq!(decoded.file().sources(), [edge, media, mediafilez]);
}
