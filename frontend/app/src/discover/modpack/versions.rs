// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{Discover, VersionList};
use crate::discover::{
    Lookup, LookupError, Page, PageCursor, Query, UiKey, VersionSummary, lookup,
    submit_latest_window_reply,
};
use axlauncher_ui::{Context, Window};

const MODPACK_VERSIONS: UiKey = "discover.modpack-versions";

impl Discover {
    pub(in crate::discover) fn is_pack_version_selected(&self, id: &str) -> bool {
        self.modpack.version.as_deref() == Some(id)
    }

    pub(in crate::discover) fn select_pack_version(
        &mut self,
        version: String,
        cx: &mut Context<'_, Self>,
    ) {
        self.modpack.version = Some(version);
        cx.notify();
    }

    pub(in crate::discover) fn load_pack_versions(
        &mut self,
        cursor: Option<PageCursor>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(pack) = &self.modpack.chosen else {
            return;
        };
        let append = cursor.is_some();
        if !append {
            self.modpack.versions = VersionList::Loading;
        }
        let (sender, cancel) = futures::channel::oneshot::channel();
        self.modpack.request = Some(sender);
        let cancelled = async move {
            match cancel.await {
                Ok(()) | Err(futures::channel::oneshot::Canceled) => (),
            }
        };
        let query = Query::Versions {
            project_id: pack.project_id.clone(),
            cursor,
        };
        let reply = lookup(
            &self.events,
            self.paths.clone(),
            pack.provider,
            query,
            cancelled,
        );
        submit_latest_window_reply(
            &self.modpack.scheduler,
            MODPACK_VERSIONS,
            reply,
            move |view, result, _, _| view.finish_pack_versions(result, append),
            window,
            cx,
        );
        cx.notify();
    }

    fn finish_pack_versions(&mut self, result: Result<Lookup, LookupError>, append: bool) {
        self.modpack.request = None;
        match result {
            Ok(Lookup::Versions(page)) => self.apply_pack_versions(page, append),
            Err(error) => self.modpack.versions = VersionList::Failed(error.to_string()),
            _ => return,
        }
        self.modpack.select_default();
    }

    fn apply_pack_versions(&mut self, mut page: Page<VersionSummary>, append: bool) {
        if let VersionList::Ready(current) = &mut self.modpack.versions
            && append
        {
            let seen: std::collections::BTreeSet<_> =
                current.items.iter().map(|item| item.id.clone()).collect();
            current.items.extend(
                page.items
                    .into_iter()
                    .filter(|item| !seen.contains(&item.id)),
            );
            current.next = page.next;
            return;
        }
        if let Some(pinned) = self
            .modpack
            .pinned
            .as_ref()
            .filter(|pinned| !page.items.iter().any(|version| version.id == pinned.id))
        {
            page.items.push(pinned.clone());
        }
        self.modpack.versions = VersionList::Ready(page);
    }
}
