// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

pub(super) fn kill(pid: u32) {
    let pid = pid.to_string();
    let mut command;
    #[cfg(windows)]
    {
        command = std::process::Command::new("taskkill");
        command.args(["/F", "/PID", &pid]);
    }
    #[cfg(unix)]
    {
        command = std::process::Command::new("kill");
        command.args(["-KILL", &pid]);
    }
    assert!(command.status().unwrap().success());
}
