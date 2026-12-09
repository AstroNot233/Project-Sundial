// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::process::{Child, Command, Stdio};

pub(crate) struct MarkedChild(Child);

impl MarkedChild {
    pub(crate) fn spawn(marker: &str) -> Self {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args([
                "/C",
                "ping",
                "-n",
                "30",
                "127.0.0.1",
                ">NUL",
                "&",
                "rem",
                marker,
            ]);
            command
        };
        #[cfg(unix)]
        let mut command = {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", "sleep 30", marker]);
            command
        };
        Self(
            command
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        )
    }
}

impl Drop for MarkedChild {
    fn drop(&mut self) {
        if self.0.try_wait().unwrap().is_none() {
            self.0.kill().unwrap();
        }
        self.0.wait().unwrap();
    }
}
