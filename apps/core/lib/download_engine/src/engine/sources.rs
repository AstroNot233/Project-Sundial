// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::borrow::Cow;

use axlauncher_network_spi::Network;

pub(super) fn ordered_sources<'a>(
    network: &impl Network,
    originals: &[&'a str],
    has_digest: bool,
) -> Vec<Cow<'a, str>> {
    let mut sources = Vec::with_capacity(originals.len());
    let mut fallback = Vec::new();
    for &original in originals {
        if sources.contains(&Cow::Borrowed(original)) {
            continue;
        }
        match network.download_mirror(original, has_digest) {
            Some(mirror) if mirror.preferred => push_source(&mut sources, Cow::Owned(mirror.url)),
            Some(mirror) => fallback.push(Cow::Owned(mirror.url)),
            None => (),
        }
        push_source(&mut sources, Cow::Borrowed(original));
    }
    for mirror in fallback {
        push_source(&mut sources, mirror);
    }
    sources
}

fn push_source<'a>(sources: &mut Vec<Cow<'a, str>>, source: Cow<'a, str>) {
    if !sources.contains(&source) {
        sources.push(source);
    }
}
