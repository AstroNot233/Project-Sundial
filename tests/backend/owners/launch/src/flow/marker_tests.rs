// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn diagnostic_previews_omit_the_actual_attempt_marker() {
    let fixture = Fixture::new();
    let java = FakeJava::found(fixture.java());
    let mut request = fixture.request();
    let data = axlauncher_storage::DataDir::isolated(fixture.game_root()).unwrap();
    request.game_marker = Some(axlauncher_storage::GameMarker::new(
        &data,
        uuid::Uuid::new_v4(),
    ));
    let command = preview(&java, &request).unwrap();
    assert!(
        !command
            .args
            .iter()
            .any(|argument| argument.starts_with("-Daxolotl.game="))
    );
}
