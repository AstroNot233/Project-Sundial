// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_worker::downloads::Reply;

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn the_download_worker_reports_a_confirmed_404_before_its_terminal_reply() {
    let fixture = Fixture::new();
    let worker = fixture.downloads();
    let root = fixture.data.path(DataPath::Root);
    let destination = root.join("missing.bin");
    let (url, _server) = serve_file(
        false,
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 3\r\nConnection: close\r\n\r\n",
    );
    let mut request = worker
        .request(&fixture.data, transfer(&url, &destination))
        .unwrap();
    run(async {
        assert!(matches!(
            request.next().await,
            Some(Event::Reply(Reply::NotFound))
        ));
        assert!(finish(&mut request).await.unwrap_err().contains("HTTP 404"));
    });
    assert!(!destination.exists());
    fixture.wait_for_cleanup();
}
