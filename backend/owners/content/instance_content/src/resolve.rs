// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use axlauncher_content_index::{ContentIndex, Freshen, IndexError, Target};
use axlauncher_spi::modrinth::CatalogError;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::{
    RemoteCoverage, curseforge, database,
    file_reads::LocalHash,
    icons, modrinth,
    modrinth::ResolveError,
    ports::{CurseForgeCatalog, IconSource, ModrinthCatalog},
};

impl From<ResolveError> for RemoteCoverage {
    fn from(error: ResolveError) -> Self {
        match error {
            ResolveError::Remote(CatalogError::RateLimited {
                retry_after_seconds,
            }) => Self::RateLimited {
                retry_after_seconds,
            },
            ResolveError::Remote(_) => Self::Offline,
            ResolveError::Index(_) => Self::IndexUnavailable,
        }
    }
}

/// Independent provider results let available catalogs finish during an outage.
pub async fn identify_archives(
    index: &ContentIndex,
    locals: Vec<LocalHash>,
    modern: Option<&impl ModrinthCatalog>,
    forge: Option<&impl CurseForgeCatalog>,
    budget: Duration,
) -> (RemoteCoverage, RemoteCoverage) {
    let hashes = locals.iter().map(LocalHash::digest).collect();
    let modern = async {
        let Some(modern) = modern else {
            return RemoteCoverage::Offline;
        };
        let refresh = async {
            let projects =
                modrinth::refresh_matches(index, modern, hashes, Freshen::Expired).await?;
            modrinth::refresh_projects(index, modern, projects, Freshen::Expired).await
        };
        match refresh.await {
            Ok(()) => RemoteCoverage::Modrinth,
            Err(error) => error.into(),
        }
    };
    let forge = async {
        let mut fallback = curseforge::Fallback::new(forge);
        let stop = CancellationToken::new();
        let _cancel = stop.clone().drop_guard();
        match fallback
            .resolve(index, locals, None, Freshen::Expired, &stop)
            .await
        {
            Ok(()) => fallback.coverage(),
            Err(_) => RemoteCoverage::IndexUnavailable,
        }
    };
    let (modern, forge) = tokio::join!(
        tokio::time::timeout(budget, modern),
        tokio::time::timeout(budget, forge)
    );
    (
        modern.unwrap_or(RemoteCoverage::TimedOut),
        forge.unwrap_or(RemoteCoverage::TimedOut),
    )
}

/// Resolves an inventory stream against the configured catalogs.
pub async fn resolve(
    index: ContentIndex,
    mut hashes: mpsc::UnboundedReceiver<LocalHash>,
    context: ResolveContext<'_, impl ModrinthCatalog, impl CurseForgeCatalog, impl IconSource>,
) -> RemoteCoverage {
    let stop = context.stop;
    let work = resolve_batches(index, &mut hashes, context);
    tokio::select! {
        biased;
        () = stop.cancelled() => RemoteCoverage::Offline,
        result = work => result.unwrap_or_else(|error| {
            tracing::warn!(%error, "content refresh could not use the content index");
            RemoteCoverage::IndexUnavailable
        }),
    }
}

/// A completed stage in one batch of shared catalog work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveProgress {
    LookupsProcessed(usize),
    UpdatesChecked,
    IconsChecked,
}

pub struct ResolveContext<'a, M, C, I> {
    pub catalog: &'a M,
    pub forge: Option<&'a C>,
    pub icons: &'a I,
    pub progress: &'a mpsc::UnboundedSender<ResolveProgress>,
    pub mode: Freshen,
    pub target: Option<&'a Target>,
    pub stop: &'a CancellationToken,
    pub include_icons: bool,
}

async fn resolve_batches(
    index: ContentIndex,
    hashes: &mut mpsc::UnboundedReceiver<LocalHash>,
    context: ResolveContext<'_, impl ModrinthCatalog, impl CurseForgeCatalog, impl IconSource>,
) -> Result<RemoteCoverage, IndexError> {
    let mut batcher = Batcher::new();
    let mut seen = BTreeMap::new();
    let mut forge = curseforge::Fallback::new(context.forge);
    let mut failure = None;
    loop {
        let mut batch = batcher.receive(hashes).await;
        if batch.is_empty() {
            break;
        }
        batch.sort_by_key(|hash| !hash.is_mod());
        batch.retain(|hash| hash.mark_seen(&mut seen));
        let batch_size = batch.len();
        match context.resolve_batch(&index, &mut forge, batch).await {
            Ok(()) => {}
            Err(ResolveError::Index(error)) => return Err(error),
            Err(error @ ResolveError::Remote(_)) => {
                tracing::warn!(%error, batch_size, "Modrinth content refresh batch was incomplete");
                failure = Some(combine_coverage(failure, error.into()));
            }
        }
    }
    database(index, |index| index.collect()).await?;
    Ok(combine_coverage(failure, forge.coverage()))
}

fn combine_coverage(failure: Option<RemoteCoverage>, next: RemoteCoverage) -> RemoteCoverage {
    use RemoteCoverage::RateLimited;

    match (failure, next) {
        (
            Some(RateLimited {
                retry_after_seconds,
            }),
            RateLimited {
                retry_after_seconds: next,
            },
        ) => RateLimited {
            retry_after_seconds: retry_after_seconds.max(next),
        },
        (_, limited @ RateLimited { .. }) => limited,
        (Some(failure), _) => failure,
        (None, coverage) => coverage,
    }
}

impl<'a, M: ModrinthCatalog, C: CurseForgeCatalog, I: IconSource> ResolveContext<'a, M, C, I> {
    async fn resolve_batch(
        &self,
        index: &ContentIndex,
        forge: &mut curseforge::Fallback<'a, C>,
        locals: Vec<LocalHash>,
    ) -> Result<(), ResolveError> {
        let hashes: Vec<_> = locals.iter().map(LocalHash::digest).collect();
        let mods: Vec<_> = locals
            .iter()
            .filter(|file| file.is_mod())
            .map(LocalHash::digest)
            .collect();
        let projects =
            match modrinth::refresh_matches(index, self.catalog, hashes.clone(), self.mode).await {
                Err(error @ ResolveError::Index(_)) => return Err(error),
                result => result,
            };
        forge
            .resolve(index, locals, self.target, self.mode, self.stop)
            .await?;
        self.report(ResolveProgress::LookupsProcessed(hashes.len()));
        modrinth::refresh_projects(index, self.catalog, projects?, self.mode).await?;
        if let Some(target) = self.target.filter(|_| !mods.is_empty()) {
            modrinth::check_updates(index, self.catalog, mods, target.clone(), self.mode).await?;
            self.report(ResolveProgress::UpdatesChecked);
        }
        if self.include_icons {
            icons::refresh_for_hashes(index, self.icons, hashes, self.stop).await;
            self.report(ResolveProgress::IconsChecked);
        }
        Ok(())
    }

    fn report(&self, progress: ResolveProgress) {
        if self.progress.send(progress).is_err() {
            tracing::trace!("content resolution progress receiver closed");
        }
    }
}

const FIRST_BATCH: usize = 16;
const MAX_BATCH: usize = 100;
const FLUSH_DELAY: Duration = Duration::from_secs(1);

struct Batcher<T> {
    pending: Vec<T>,
    limit: usize,
    deadline: Option<Instant>,
}

impl<T> Batcher<T> {
    fn new() -> Self {
        Self {
            pending: Vec::new(),
            limit: FIRST_BATCH,
            deadline: None,
        }
    }

    fn push(&mut self, item: T, now: Instant) {
        self.deadline.get_or_insert(now + FLUSH_DELAY);
        self.pending.push(item);
    }

    fn ready(&self, now: Instant) -> bool {
        self.pending.len() >= self.limit || self.deadline.is_some_and(|deadline| now >= deadline)
    }

    fn take(&mut self) -> Vec<T> {
        self.limit = MAX_BATCH;
        self.deadline = None;
        std::mem::take(&mut self.pending)
    }

    async fn receive(&mut self, inbox: &mut mpsc::UnboundedReceiver<T>) -> Vec<T> {
        while !self.ready(Instant::now())
            && let Some(item) = self.next(inbox).await
        {
            self.push(item, Instant::now());
        }
        self.take()
    }

    async fn next(&self, inbox: &mut mpsc::UnboundedReceiver<T>) -> Option<T> {
        match self.deadline {
            Some(deadline) => tokio::time::timeout_at(deadline.into(), inbox.recv())
                .await
                .ok()
                .flatten(),
            None => inbox.recv().await,
        }
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/instance_content/src/resolve.rs"]
mod tests;
