use super::{DownloadSite, MetadataError, ModpackVersion, lookup_error, modpack_lookup_error};

#[test]
fn only_a_project_lookup_maps_404_to_a_missing_modpack() {
    let not_found = MetadataError::Http(404);
    assert_eq!(lookup_error(not_found), "BBSMC returned HTTP 404.");
    assert_eq!(modpack_lookup_error(not_found), "BBSMC modpack not found.");
}

#[test]
fn cdn_and_cloud_downloads_share_the_same_browser_choices() {
    let version: ModpackVersion = serde_json::from_value(serde_json::json!({
        "id": "Vt03UhFi",
        "project_id": "1p2TFl6X",
        "name": "Example pack",
        "version_number": "3.5.2",
        "date_published": "2026-02-26T16:24:58.070251Z",
        "version_type": "beta",
        "game_versions": ["1.20.1"],
        "loaders": ["fabric"],
        "disk_only": true,
        "files": [
            { "filename": "client.mrpack", "url": cdn("client.mrpack?token=example"), "primary": true },
            { "filename": "client.mrpack", "url": cdn("client.mrpack?token=example") },
            { "filename": "variant.zip", "url": cdn("variant.zip") },
            { "filename": "client.zip", "url": cdn("image.webp") },
            { "filename": "external.zip", "url": "https://cdn.bbsmc.net.example.org/bbsmc/data/1p2TFl6X/versions/Vt03UhFi/external.zip" },
            { "filename": "wrong.zip", "url": "https://cdn.bbsmc.net/bbsmc/data/1p2TFl6X/versions/wrong/wrong.zip" },
            { "filename": "", "url": "https://pan.quark.cn/s/test" }
        ],
        "disk_urls": [
            { "url": "https://pan.baidu.com/s/test?pwd=1234" },
            { "url": "https://pan.baidu.com/s/test?pwd=1234" },
            { "url": "https://pan.quark.cn/s/test" },
            { "url": "https://pan.xunlei.com/s/test" },
            { "url": "https://cdn.bbsmc.net/bbsmc/example.mrpack" },
            { "url": "https://www.curseforge.com/minecraft/modpacks/example/download/42" },
            { "url": "http://pan.quark.cn/s/test" },
            { "url": "https://pan.quark.cn.example.org/s/test" }
        ]
    }))
    .unwrap();
    let (version, links) = version.into_parts();
    assert_eq!(version.version_number, "3.5.2");
    assert!(
        matches!(links.as_slice(), [baidu, quark, xunlei, mrpack, zip]
        if matches!(baidu.site(), DownloadSite::Baidu)
            && baidu.url().query() == Some("pwd=1234")
            && matches!(quark.site(), DownloadSite::Quark)
            && matches!(xunlei.site(), DownloadSite::Xunlei)
            && matches!(mrpack.site(), DownloadSite::BbsMcCdn(name) if name == "client.mrpack")
            && mrpack.url().query() == Some("token=example")
            && matches!(zip.site(), DownloadSite::BbsMcCdn(name) if name == "variant.zip"))
    );
}

#[test]
fn a_cdn_link_is_available_when_no_cloud_drive_is_listed() {
    let version: ModpackVersion = serde_json::from_value(serde_json::json!({
        "id": "Vt03UhFi",
        "project_id": "1p2TFl6X",
        "version_number": "3.5.2",
        "date_published": "2026-02-26T16:24:58.070251Z",
        "version_type": "beta",
        "game_versions": ["1.20.1"],
        "loaders": ["fabric"],
        "files": [{ "filename": "client.zip", "url": cdn("client.zip") }],
        "disk_urls": null
    }))
    .unwrap();
    let (_, links) = version.into_parts();
    assert!(matches!(links.as_slice(), [link] if link.url().as_str() == cdn("client.zip")));
}

fn cdn(file: &str) -> String {
    format!("https://cdn.bbsmc.net/bbsmc/data/1p2TFl6X/versions/Vt03UhFi/{file}")
}
