// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn launch_marker_and_console_encoding_precede_the_main_class() {
    let temp = TempDir::new();
    let (version, mut layout) = fixture(&temp.0, "1.21");
    layout.game_marker = Some("-Daxolotl.game=root.attempt".to_owned());
    for major in [Some(8), Some(18), Some(19), Some(21), None] {
        layout.java_major = major;
        let command = build(
            Path::new("java"),
            &version,
            &layout,
            &Session::offline("Player"),
            &windows(),
            None,
        )
        .unwrap();
        let main = command
            .args
            .iter()
            .position(|argument| argument == &version.main_class)
            .unwrap();
        assert!(command.args[..main].contains(layout.game_marker.as_ref().unwrap()));
        assert_eq!(
            command.args[..main].contains(&"-Dstdout.encoding=UTF-8".to_owned()),
            major.is_none_or(|major| major >= 19)
        );
        assert_eq!(
            command.args[..main].contains(&"-Dsun.stdout.encoding=UTF-8".to_owned()),
            major.is_none_or(|major| major < 19)
        );
    }
}
