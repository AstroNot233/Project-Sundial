// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    cmp::Reverse,
    collections::{BTreeSet, VecDeque},
    sync::Arc,
};

use super::fusion::{RankedWindow, Take, kway_take, rrf_window};
use super::{ProjectSummary, Provider, SourceWindow};
use crate::desktop::content_catalog::{
    PAGE_SIZE, SearchOrder, SkipReason, SourceStatus,
    identity::{PairMap, ProjectPair, SourceRef},
};

const WINDOW: usize = PAGE_SIZE as usize;

pub(in crate::desktop::content_catalog) struct Pending {
    index: usize,
    provider: Provider,
    cursor: Cursor,
}

impl Pending {
    fn index(&self) -> usize {
        self.index
    }

    pub(in crate::desktop::content_catalog) fn provider(&self) -> Provider {
        self.provider
    }

    pub(in crate::desktop::content_catalog) fn cursor(&self) -> Cursor {
        self.cursor
    }
}

/// A continuation for either a version listing or a discovery search.
#[derive(Clone)]
pub struct PageCursor(CursorState);

#[derive(Clone)]
enum CursorState {
    Provider(Cursor),
    Search(Box<SearchCursor>),
}

impl PageCursor {
    pub(in crate::desktop::content_catalog) fn new(cursor: Cursor) -> Self {
        Self(CursorState::Provider(cursor))
    }

    pub(in crate::desktop::content_catalog) fn provider_cursor(&self) -> Option<Cursor> {
        match self.0 {
            CursorState::Provider(cursor) => Some(cursor),
            CursorState::Search(_) => None,
        }
    }

    pub(in crate::desktop::content_catalog) fn search(state: SearchCursor) -> Self {
        Self(CursorState::Search(Box::new(state)))
    }

    pub(in crate::desktop::content_catalog) fn into_search(self) -> Result<SearchCursor, String> {
        match self.0 {
            CursorState::Search(state) => Ok(*state),
            CursorState::Provider(_) => Err("The page belongs to a version listing.".into()),
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::desktop::content_catalog) enum Cursor {
    Modrinth(u32),
    CurseForge(crate::desktop::curseforge::PageRequest),
    BbsMc(u32),
}

impl Cursor {
    pub(in crate::desktop::content_catalog) fn rank_offset(self) -> usize {
        match self {
            Self::Modrinth(offset) | Self::BbsMc(offset) => offset as usize,
            Self::CurseForge(page) => page.index() as usize,
        }
    }

    fn first(provider: Provider) -> Result<Self, String> {
        Ok(match provider {
            Provider::Modrinth => Self::Modrinth(0),
            Provider::CurseForge => Self::CurseForge(
                crate::desktop::curseforge::PageRequest::new(0, super::super::PAGE_SIZE)
                    .map_err(|error| error.to_string())?,
            ),
            Provider::BbsMc => Self::BbsMc(0),
        })
    }
}

#[derive(Clone)]
enum SourceState {
    Live(Cursor),
    Exhausted,
    Failed(String),
    Skipped(SkipReason),
}

impl SourceState {
    fn status(&self) -> SourceStatus {
        match self {
            Self::Live(_) | Self::Exhausted => SourceStatus::Ok,
            Self::Failed(error) => SourceStatus::Failed(error.clone()),
            Self::Skipped(reason) => SourceStatus::Skipped(*reason),
        }
    }

    fn cursor(&self) -> Option<Cursor> {
        match self {
            Self::Live(cursor) => Some(*cursor),
            _ => None,
        }
    }
}

#[derive(Clone)]
struct Source {
    provider: Provider,
    state: SourceState,
}

impl Source {
    fn new(provider: Provider, status: SourceStatus) -> Result<Self, String> {
        let state = match status {
            SourceStatus::Ok => SourceState::Live(Cursor::first(provider)?),
            SourceStatus::Failed(error) => SourceState::Failed(error),
            SourceStatus::Skipped(reason) => SourceState::Skipped(reason),
        };
        Ok(Self { provider, state })
    }
}

#[derive(Clone)]
enum Merge {
    Rrf(VecDeque<ProjectSummary>),
    Downloads(Vec<VecDeque<ProjectSummary>>),
}

#[derive(Clone)]
pub(in crate::desktop::content_catalog) struct SearchCursor {
    sources: Vec<Source>,
    local: Arc<[ProjectSummary]>,
    window: usize,
    merge: Merge,
    seen: Arc<BTreeSet<SourceRef>>,
    pairs: Arc<PairMap>,
}

impl SearchCursor {
    pub(in crate::desktop::content_catalog) fn pair_snapshot(&self) -> Arc<PairMap> {
        Arc::clone(&self.pairs)
    }

    pub(in crate::desktop::content_catalog) fn finish(
        self,
        items: &mut [ProjectSummary],
        known: &PairMap,
    ) -> (
        Option<PageCursor>,
        Vec<(Provider, SourceStatus)>,
        Vec<ProjectPair>,
    ) {
        let sources = self
            .sources
            .iter()
            .map(|source| (source.provider, source.state.status()))
            .collect();
        for item in items {
            item.identify(&self.pairs);
        }
        let learned = self.pairs.new_pairs(known);
        let next = self.has_more().then(|| PageCursor::search(self));
        (next, sources, learned)
    }

    pub(in crate::desktop::content_catalog) fn new(
        statuses: impl Iterator<Item = (Provider, SourceStatus)>,
        order: SearchOrder,
        pairs: Arc<PairMap>,
    ) -> Result<Self, String> {
        let sources = statuses
            .map(|(provider, status)| Source::new(provider, status))
            .collect::<Result<Vec<_>, _>>()?;
        let merge = match order {
            SearchOrder::Automatic => Merge::Rrf(VecDeque::new()),
            SearchOrder::Downloads => Merge::Downloads(vec![VecDeque::new(); sources.len() + 1]),
        };
        Ok(Self {
            sources,
            local: Arc::default(),
            window: 0,
            merge,
            seen: Arc::default(),
            pairs,
        })
    }

    pub(in crate::desktop::content_catalog) fn ready(&self) -> Vec<Pending> {
        self.sources
            .iter()
            .enumerate()
            .filter_map(|(index, source)| {
                Some(Pending {
                    index,
                    provider: source.provider,
                    cursor: source.state.cursor()?,
                })
            })
            .collect()
    }

    fn has_more(&self) -> bool {
        self.sources
            .iter()
            .any(|source| source.state.cursor().is_some())
            || match &self.merge {
                Merge::Rrf(buffer) => !buffer.is_empty() || self.window * WINDOW < self.local.len(),
                Merge::Downloads(queues) => queues.iter().any(|queue| !queue.is_empty()),
            }
    }

    fn set_local(&mut self, mut local: Vec<ProjectSummary>) {
        if matches!(self.merge, Merge::Downloads(_)) {
            local.sort_by_key(|project| Reverse(project.downloads.unwrap_or_default()));
        }
        let mut identities = BTreeSet::new();
        local.retain(|item| identities.insert(self.pairs.identity(&item.source_ref()).clone()));
        self.local = local.into();
        if let Merge::Downloads(queues) = &mut self.merge {
            queues[0].extend(self.local.iter().cloned());
        }
    }

    fn admit(&mut self, item: &ProjectSummary) -> bool {
        let reference = item.source_ref();
        let counterpart = self.pairs.counterpart(&reference);
        let seen = Arc::make_mut(&mut self.seen);
        let is_new = seen.insert(reference);
        let other_new = counterpart.is_none_or(|other| seen.insert(other.clone()));
        is_new && other_new
    }

    pub(in crate::desktop::content_catalog) fn take(&mut self) -> Take<Pending> {
        loop {
            match self.take_next() {
                Take::Item(item) if !self.admit(&item) => continue,
                remaining => return remaining,
            }
        }
    }

    fn take_next(&mut self) -> Take<Pending> {
        let live = self.ready();
        match &mut self.merge {
            Merge::Rrf(buffer) => match buffer.pop_front() {
                Some(item) => Take::Item(Box::new(item)),
                None if live.is_empty() && self.window * WINDOW >= self.local.len() => Take::Done,
                None => Take::Refill(live),
            },
            Merge::Downloads(queues) => kway_take(queues, live, Pending::index),
        }
    }

    fn append(&mut self, batch: Vec<RankedWindow>) {
        match &mut self.merge {
            Merge::Rrf(buffer) => {
                let offset = self.window * WINDOW;
                let items = self
                    .local
                    .iter()
                    .skip(offset)
                    .take(WINDOW)
                    .cloned()
                    .collect();
                let local = RankedWindow {
                    source: 0,
                    offset,
                    items,
                };
                buffer.extend(rrf_window(std::iter::once(local).chain(batch), &self.pairs));
                self.window += 1;
            }
            Merge::Downloads(queues) => batch
                .into_iter()
                .for_each(|window| queues[window.source].extend(window.items)),
        }
    }

    pub(in crate::desktop::content_catalog) fn apply(
        &mut self,
        batch: Vec<(Pending, Result<(SourceWindow, Vec<ProjectPair>), String>)>,
        local: Option<Vec<ProjectSummary>>,
    ) {
        let ranked = batch
            .into_iter()
            .filter_map(|(pending, result)| self.apply_window(pending, result))
            .collect();
        if let Some(local) = local {
            self.set_local(local);
        }
        self.append(ranked);
    }

    fn apply_window(
        &mut self,
        pending: Pending,
        result: Result<(SourceWindow, Vec<ProjectPair>), String>,
    ) -> Option<RankedWindow> {
        let source = &mut self.sources[pending.index];
        let (window, learned) = match result {
            Ok(success) => success,
            Err(error) => {
                source.state = SourceState::Failed(error);
                return None;
            }
        };
        source.state = window
            .next
            .map_or(SourceState::Exhausted, SourceState::Live);
        if !learned.is_empty() {
            Arc::make_mut(&mut self.pairs).extend(&learned);
        }
        Some(RankedWindow {
            source: pending.index + 1,
            offset: pending.cursor.rank_offset(),
            items: window.items,
        })
    }
}
