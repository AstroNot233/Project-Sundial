use super::{CloudDrive, ModpackVersion};

#[test]
fn cloud_links_keep_share_parameters_and_discard_cdn_and_other_urls() {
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
        "files": [{
            "url": "https://cdn.bbsmc.net/bbsmc/example.mrpack"
        }],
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
    assert!(matches!(links.as_slice(), [baidu, quark, xunlei]
        if matches!(baidu.drive(), CloudDrive::Baidu)
            && baidu.url().query() == Some("pwd=1234")
            && matches!(quark.drive(), CloudDrive::Quark)
            && matches!(xunlei.drive(), CloudDrive::Xunlei)));
}
