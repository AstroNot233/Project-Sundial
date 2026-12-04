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
            mode: axlauncher_download_spi::DownloadMode::Standalone,
        },
        None,
    )
    .unwrap();
    let wire = serde_json::to_value(&transfer).unwrap();
    assert_eq!(wire["route"], serde_json::json!({ "Pack": "CurseForge" }));
    let decoded: Transfer = serde_json::from_value(wire).unwrap();
    assert_eq!(decoded.file().sources(), [edge, media, mediafilez]);
}

#[test]
fn asset_requests_keep_their_mode_across_the_worker_pipe() {
    let file = File::new(
        DownloadJob {
            mode: DownloadMode::MinecraftAsset,
            sources: &["https://resources.download.minecraft.net/ab/example"],
            destination: std::path::Path::new("asset"),
            sha1: Some("a9993e364706816aba3e25717850c26c9cd0d89d"),
            sha1_alternatives: &[],
            size: Some(3),
        },
        None,
    )
    .unwrap();
    let transfer = Transfer::with_file(Route::default(), file);
    let decoded: Transfer =
        serde_json::from_slice(&serde_json::to_vec(&transfer).unwrap()).unwrap();
    let file = decoded.file();
    assert_eq!(file.job(&file.sources()).mode, DownloadMode::MinecraftAsset);
}
