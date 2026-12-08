// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::path::PathBuf;

use axlauncher_core::desktop::modpacks::ManualFilePrompt;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, AsyncWindowContext, Button, Context, Disableable, Entity,
    IntoElement, Label, Link, Render, SharedString, WeakEntity, Window, h_flex, v_flex,
};

use crate::i18n::tr;

use crate::file_picker::choose_file;

#[derive(Default)]
pub(crate) struct ManualDownloads {
    pending: Vec<ManualFilePrompt>,
    chosen: BTreeMap<String, PathBuf>,
    picking: bool,
    error: Option<String>,
}

impl ManualDownloads {
    pub(crate) fn pending_count(&self) -> usize {
        self.pending.len()
    }
    pub(crate) fn has_selection(&self) -> bool {
        !self.chosen.is_empty()
    }

    pub(crate) fn catalog_rows(manual: &Entity<Self>, cx: &App) -> Vec<AnyElement> {
        let view = manual.read(cx);
        let mut rows = view
            .pending
            .iter()
            .enumerate()
            .map(|(index, file)| view.catalog_row(index, file, manual, cx))
            .collect::<Vec<_>>();
        rows.extend(view.error.as_ref().map(|error| {
            axlauncher_ui::cart_note(error.clone(), axlauncher_ui::NoteTone::Danger, None, cx)
                .into_any_element()
        }));
        rows
    }

    fn catalog_row(
        &self,
        index: usize,
        file: &ManualFilePrompt,
        manual: &Entity<Self>,
        cx: &App,
    ) -> AnyElement {
        use axlauncher_ui::{
            DesignIcon, Icon, IconName, cart_art, cart_row, cart_row_name, cart_row_text,
            compact_secondary_button, filled_icon_button,
        };
        let path = file.path();
        let name = path.rsplit('/').next().unwrap_or(path);
        let chosen = self
            .chosen
            .get(path)
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy());
        let detail = chosen.as_ref().map_or_else(
            || tr(cx, "modpack-manual.missing").to_owned(),
            |file| crate::i18n::interpolate(tr(cx, "modpack-manual.chosen"), &[("file", file)]),
        );
        let label = if chosen.is_some() {
            tr(cx, "modpacks.manual.replace")
        } else {
            tr(cx, "modpacks.manual.choose")
        };
        let open = file.url().to_owned();
        let target = path.to_owned();
        let manual = manual.downgrade();
        cart_row(("modpack-manual", index), index, cx)
            .child(
                cart_art(cx)
                    .child(Icon::new(DesignIcon::Package).text_color(cx.theme().muted_foreground)),
            )
            .child(cart_row_text(
                cart_row_name(name.to_owned(), cx),
                detail,
                cx,
            ))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        filled_icon_button(
                            ("modpack-manual-open", index),
                            IconName::ExternalLink,
                            tr(cx, "modpacks.manual.open-page"),
                            true,
                            cx,
                        )
                        .on_click(move |_, _, cx| cx.open_url(&open)),
                    )
                    .child(
                        compact_secondary_button(
                            ("modpack-manual-choose", index),
                            self.picking,
                            cx,
                        )
                        .label(label)
                        .on_click(move |_, window, cx| {
                            choose_catalog_file(&manual, &target, window, cx);
                        }),
                    ),
            )
            .into_any_element()
    }

    pub(in crate::modpacks) fn replace_pending(
        view: &Entity<Self>,
        mut files: Vec<ManualFilePrompt>,
        app: &mut App,
    ) {
        files.sort_unstable_by(|left, right| left.path().cmp(right.path()));
        view.update(app, |manual, cx| {
            manual
                .chosen
                .retain(|path, _| files.iter().any(|file| file.path() == path));
            manual.pending = files;
            cx.notify();
        });
    }

    pub(crate) fn picking(&self) -> bool {
        self.picking
    }
    pub(in crate::modpacks) fn selected_paths(&self) -> BTreeMap<String, PathBuf> {
        self.chosen.clone()
    }

    fn row(&self, file: &ManualFilePrompt, cx: &mut Context<'_, Self>) -> AnyElement {
        let path = file.path().to_owned();
        let muted = cx.theme().muted_foreground;
        let chosen = self
            .chosen
            .get(&path)
            .and_then(|path| path.file_name())
            .map(|value| value.to_string_lossy().into_owned());
        v_flex()
            .gap_1()
            .child(Label::new(path.clone()).text_sm())
            .when_some(file.reason().map(str::to_owned), |column, reason| {
                column.child(Label::new(reason).text_xs().text_color(muted))
            })
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Link::new(SharedString::from(format!("download-{path}")))
                            .href(file.url().to_owned())
                            .child(tr(cx, "modpacks.manual.open-page")),
                    )
                    .child(
                        Button::new(SharedString::from(format!("select-{path}")))
                            .label(if chosen.is_some() {
                                tr(cx, "modpacks.manual.replace")
                            } else {
                                tr(cx, "modpacks.manual.choose")
                            })
                            .disabled(self.picking)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.choose_local_file(path.clone(), window, cx)
                            })),
                    )
                    .when_some(chosen, |row, name| {
                        row.child(Label::new(name).text_xs().text_color(muted))
                    }),
            )
            .into_any_element()
    }
}

fn choose_catalog_file(
    manual: &WeakEntity<ManualDownloads>,
    target: &str,
    window: &mut Window,
    cx: &mut App,
) {
    if let Err(error) = manual.update(cx, |view, cx| {
        view.choose_local_file(target.to_owned(), window, cx)
    }) {
        tracing::debug!(%error, "manual file selection arrived after the pack task closed");
    }
}

impl ManualDownloads {
    fn choose_local_file(
        &mut self,
        target: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.picking {
            return;
        }
        self.picking = true;
        self.error = None;
        let selection = choose_file(tr(cx, "modpacks.manual.choose-downloaded"), cx);
        cx.spawn_in(window, async move |view, cx| {
            complete_selection(view, cx, target, selection.await);
        })
        .detach();
        cx.notify();
    }

    fn finish_local_file(
        &mut self,
        target: String,
        result: Result<Option<PathBuf>, String>,
        cx: &mut Context<'_, Self>,
    ) {
        self.picking = false;
        match result {
            Ok(Some(path)) => {
                self.chosen.insert(target, path);
            }
            Ok(None) => {}
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }
}

impl Render for ManualDownloads {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let danger = cx.theme().danger;
        v_flex()
            .gap_2()
            .child(Label::new(tr(cx, "modpacks.manual.files")).text_sm())
            .children(self.pending.iter().map(|file| self.row(file, cx)))
            .when_some(self.error.clone(), |column, error| {
                column.child(Label::new(error).text_sm().text_color(danger))
            })
    }
}

fn complete_selection(
    view: WeakEntity<ManualDownloads>,
    cx: &mut AsyncWindowContext,
    target: String,
    result: Result<Option<PathBuf>, String>,
) {
    let _ = view.update_in(cx, |view, _, cx| view.finish_local_file(target, result, cx));
}
