// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use axlauncher_core::desktop::content_catalog::{CatalogDownloadError, VersionFile};
use axlauncher_core::desktop::downloads::DownloadCenter;
use axlauncher_core::storage::{DataDir, DataPath};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{ActiveTheme, AsyncApp, Context, Label, WeakEntity};

use crate::i18n::{interpolate, tr};

use super::Discover;

#[derive(Default)]
pub(super) enum Status {
    #[default]
    Idle,
    Choosing,
    Downloading(String),
    Saved(PathBuf),
    Cancelled,
    Failed(String),
}

impl Status {
    pub(super) fn is_busy(&self) -> bool {
        matches!(self, Self::Choosing | Self::Downloading(_))
    }

    pub(super) fn label(&self, cx: &axlauncher_ui::App) -> Option<Label> {
        let (message, color) = match self {
            Self::Idle | Self::Choosing => return None,
            Self::Downloading(name) => (
                interpolate(tr(cx, "discover.downloading-file"), &[("name", name)]),
                cx.theme().muted_foreground,
            ),
            Self::Cancelled => (
                tr(cx, "downloads.cancelled").to_owned(),
                cx.theme().muted_foreground,
            ),
            Self::Saved(path) => (
                interpolate(
                    tr(cx, "discover.saved-file"),
                    &[("path", &path.to_string_lossy())],
                ),
                cx.theme().muted_foreground,
            ),
            Self::Failed(error) => (
                interpolate(tr(cx, "discover.download-failed"), &[("error", error)]),
                cx.theme().danger,
            ),
        };
        Some(
            Label::new(message)
                .id("catalog-download-status")
                .text_sm()
                .text_color(color),
        )
    }
}

impl Discover {
    pub(super) fn save_file(&mut self, file: VersionFile, cx: &mut Context<'_, Self>) {
        let Some(paths) = self.paths.clone() else {
            return;
        };
        if self.download.is_busy() || !file.download_available() {
            return;
        }
        let selection = cx.prompt_for_new_path(paths.path(DataPath::Root), file.suggested_name());
        self.set_download_status(Status::Choosing, cx);
        cx.spawn(async move |view, cx| {
            let selection = selection
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()));
            let status = match selection {
                Ok(Some(path)) => Self::download_to(&view, file, paths, path, cx).await,
                Ok(None) => Status::Idle,
                Err(error) => Status::Failed(error),
            };
            let _ = view.update(cx, |view, cx| view.set_download_status(status, cx));
        })
        .detach();
    }

    async fn download_to(
        view: &WeakEntity<Self>,
        file: VersionFile,
        paths: DataDir,
        path: PathBuf,
        cx: &mut AsyncApp,
    ) -> Status {
        let status = Status::Downloading(file.name().to_owned());
        let Ok(center) = view.update(cx, |view, cx| {
            view.set_download_status(status, cx);
            view.download_center.clone()
        }) else {
            return Status::Idle;
        };
        cx.background_spawn(async move { transfer(file, paths, center, path) })
            .await
    }

    fn set_download_status(&mut self, status: Status, cx: &mut Context<'_, Self>) {
        self.download = status;
        cx.notify();
    }
}

fn transfer(file: VersionFile, paths: DataDir, center: DownloadCenter, path: PathBuf) -> Status {
    match file.download(paths, &center, &path) {
        Ok(()) => Status::Saved(path),
        Err(CatalogDownloadError::Cancelled) => Status::Cancelled,
        Err(error) => Status::Failed(error.to_string()),
    }
}
