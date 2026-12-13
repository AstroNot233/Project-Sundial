// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The application asset source: GPUI Kit's component icons plus the Lucide
//! glyphs the Ardot design uses beyond that bundle.

use std::borrow::Cow;

mod loader;
pub use loader::{LoaderMark, loader_mark};

use gpui_kit::assets::{Assets as KitAssets, icon_assets};

use crate::{AssetSource, Result, SharedString};

/// Lucide glyphs from the full catalog; each one must also be listed in [`DesignIcons`].
pub use gpui_kit::assets::IconName as DesignIcon;

icon_assets!(
    DesignIcons,
    [
        Box,
        ClipboardCopy,
        Clock,
        Compass,
        Crosshair,
        Dices,
        Download,
        Expand,
        Flag,
        FolderPlus,
        Funnel,
        Hash,
        Hourglass,
        House,
        Landmark,
        Layers,
        LayoutGrid,
        LibraryBig,
        Link,
        LocateFixed,
        Lock,
        MapPin,
        Package,
        Pickaxe,
        Pin,
        Scale,
        Share,
        Share2,
        Shrink,
        Trash,
        Unlink,
    ]
);

/// Serves the design's extra icons first and falls back to the Kit bundle.
#[derive(Clone, Copy, Debug, Default)]
pub struct LauncherAssets;

impl AssetSource for LauncherAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match DesignIcons.load(path)? {
            Some(asset) => Ok(Some(asset)),
            None => KitAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = DesignIcons.list(path)?;
        paths.extend(KitAssets.list(path)?);
        Ok(paths)
    }
}
