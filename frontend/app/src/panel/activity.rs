// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The panel's in-memory activity log.

#[cfg(feature = "dev-tools")]
use std::collections::VecDeque;
#[cfg(feature = "dev-tools")]
use std::path::Path;
#[cfg(feature = "dev-tools")]
use std::time::{Duration, Instant};

#[cfg(feature = "dev-tools")]
use axlauncher_ui::prelude::*;
#[cfg(feature = "dev-tools")]
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, Context, Div, ElementId, GroupBox, IntoElement, Label,
    ScrollableElement, div, h_flex, px, v_flex,
};

#[cfg(feature = "dev-tools")]
use crate::i18n::{interpolate, language, tr};
#[cfg(feature = "dev-tools")]
use crate::launches::Launch;

#[cfg(feature = "dev-tools")]
use super::super::RootView;

#[cfg(feature = "dev-tools")]
const MAX_ENTRIES: usize = 100;

#[cfg(feature = "dev-tools")]
#[derive(Clone, Copy)]
enum Level {
    Info,
    Success,
    Error,
}

#[cfg(feature = "dev-tools")]
struct Entry {
    at: Duration,
    level: Level,
    message: Message,
}

#[cfg(feature = "dev-tools")]
enum Message {
    Diagnostic(String),
    Launch {
        directory: String,
        version: String,
        status: Launch,
    },
}

#[cfg(feature = "dev-tools")]
impl Message {
    fn render(&self, cx: &App) -> String {
        match self {
            Self::Diagnostic(message) => message.clone(),
            Self::Launch {
                directory,
                version,
                status,
            } => interpolate(
                tr(cx, "activity.launch"),
                &[
                    ("directory", directory),
                    ("version", version),
                    ("status", &status.message(language(cx))),
                ],
            ),
        }
    }
}

pub(in crate::panel) struct ActivityLog {
    #[cfg(feature = "dev-tools")]
    start: Instant,
    #[cfg(feature = "dev-tools")]
    entries: VecDeque<Entry>,
}

impl ActivityLog {
    pub(in crate::panel) fn new() -> Self {
        Self {
            #[cfg(feature = "dev-tools")]
            start: Instant::now(),
            #[cfg(feature = "dev-tools")]
            entries: VecDeque::new(),
        }
    }

    pub(in crate::panel) fn info(&mut self, message: impl Into<String>) {
        #[cfg(not(feature = "dev-tools"))]
        drop(message);
        #[cfg(feature = "dev-tools")]
        self.push(Level::Info, Message::Diagnostic(message.into()));
    }

    pub(in crate::panel) fn success(&mut self, message: impl Into<String>) {
        #[cfg(not(feature = "dev-tools"))]
        drop(message);
        #[cfg(feature = "dev-tools")]
        self.push(Level::Success, Message::Diagnostic(message.into()));
    }

    pub(in crate::panel) fn error(&mut self, message: impl Into<String>) {
        #[cfg(not(feature = "dev-tools"))]
        drop(message);
        #[cfg(feature = "dev-tools")]
        self.push(Level::Error, Message::Diagnostic(message.into()));
    }

    #[cfg(feature = "dev-tools")]
    pub(in crate::panel) fn record_launch(
        &mut self,
        directory: &Path,
        version: &str,
        status: &Launch,
    ) {
        let level = match status {
            Launch::Starting
            | Launch::Running
            | Launch::Ready { .. }
            | Launch::SlowStart { .. }
            | Launch::Stopping
            | Launch::Canceled => Level::Info,
            Launch::Exited | Launch::Stopped => Level::Success,
            Launch::NeedsInstall(_)
            | Launch::Failed(_)
            | Launch::StartupFailed { .. }
            | Launch::Crashed { .. } => Level::Error,
        };
        self.push(
            level,
            Message::Launch {
                directory: directory.display().to_string(),
                version: version.to_owned(),
                status: status.clone(),
            },
        );
    }

    #[cfg(feature = "dev-tools")]
    fn push(&mut self, level: Level, message: Message) {
        let at = self.start.elapsed();
        self.entries.push_front(Entry { at, level, message });
        self.entries.truncate(MAX_ENTRIES);
    }

    #[cfg(feature = "dev-tools")]
    fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(feature = "dev-tools")]
    fn rows(&self, cx: &App) -> Vec<Div> {
        let muted = cx.theme().muted_foreground;
        let success = cx.theme().success;
        let danger = cx.theme().danger;

        self.entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let color = match entry.level {
                    Level::Info => muted,
                    Level::Success => success,
                    Level::Error => danger,
                };
                h_flex()
                    .gap_2()
                    .child(
                        Label::new(format!("{:>7.2}s", entry.at.as_secs_f64()))
                            .id(ElementId::named_usize("activity-time", index))
                            .text_xs()
                            .text_color(muted),
                    )
                    .child(
                        Label::new(entry.message.render(cx))
                            .id(ElementId::named_usize("activity-message", index))
                            .text_xs()
                            .text_color(color),
                    )
            })
            .collect()
    }
}

#[cfg(feature = "dev-tools")]
impl RootView {
    pub(in crate::panel) fn render_activity(&self, cx: &Context<'_, Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let rows = self.activity.rows(cx);
        GroupBox::new()
            .id("activity")
            .title(
                Label::new(tr(cx, "activity.title"))
                    .text_sm()
                    .text_color(muted),
            )
            .child(
                v_flex()
                    .gap_2()
                    .when(rows.is_empty(), |column| {
                        column.child(
                            Label::new(tr(cx, "activity.empty"))
                                .text_xs()
                                .text_color(muted),
                        )
                    })
                    .child(
                        div()
                            .id("activity-scroll")
                            .max_h(px(180.))
                            .overflow_y_scrollbar()
                            .child(v_flex().gap_1().children(rows)),
                    )
                    .child(
                        h_flex().justify_end().child(
                            Button::new("activity-clear")
                                .label(tr(cx, "activity.clear"))
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.activity.clear();
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(all(test, feature = "dev-tools"))]
#[path = "../../../../tests/frontend/app/src/panel/activity.rs"]
mod tests;
