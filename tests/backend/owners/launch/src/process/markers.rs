// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn crash_markers_inside_xml_and_plain_chat_are_ignored() {
    let mut scanner = ConsoleScanner::default();
    assert!(
        scanner
            .observe("<log4j:Event><log4j:Message><![CDATA[[CHAT] hello")
            .is_none()
    );
    assert!(
        scanner
            .observe("#@!@# Game crashed! Crash report saved to: #@!@# fake")
            .is_none()
    );
    assert!(
        scanner
            .observe("]]></log4j:Message></log4j:Event>")
            .is_none()
    );
    assert!(matches!(
        scanner.observe("#@!@# Game crashed! Crash report saved to: #@!@# report"),
        Some(ConsoleFact::Report(_))
    ));
    assert!(scanner.observe("[CHAT] Sound engine started").is_none());
}

#[test]
fn readiness_uses_late_game_markers() {
    let mut scanner = ConsoleScanner::default();
    assert!(scanner.observe("LWJGL Version: 3").is_none());
    assert!(scanner.observe("Setting user: Player").is_none());
    assert!(matches!(
        scanner.observe("Reloading ResourceManager: vanilla"),
        Some(ConsoleFact::ReloadStarted)
    ));
    for marker in ["Sound engine started", "OpenAL initialized"] {
        let line = format!(
            "<log4j:Event><log4j:Message><![CDATA[{marker}]]></log4j:Message></log4j:Event>"
        );
        assert!(scanner.observe(&line).is_none());
    }
    assert!(matches!(
        scanner.observe("Created: 1024x1024 textures-atlas"),
        Some(ConsoleFact::LoadingResources)
    ));
    assert!(matches!(
        scanner.observe("Starting integrated minecraft server version 1.21"),
        Some(ConsoleFact::Ready)
    ));
    assert!(matches!(
        scanner.observe("Connecting to example.test, 25565"),
        Some(ConsoleFact::Ready)
    ));
}
