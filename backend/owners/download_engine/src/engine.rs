// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs::File;
use std::future::pending;
use std::io;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, atomic::AtomicU64};

use axlauncher_download_spi::{DownloadFailure, ExtraDigest, TransferStats};
use axlauncher_network_spi::Network;
use axlauncher_storage::AtomicFile;

use crate::DownloadJob;
use crate::blocking::{blocking, until_cancelled};
use crate::resources::Quotas;
use crate::retry::WaitBudget;
use crate::transfer::{TransferError, TransferResources};
use crate::verify::{Verification, already_verified, has_digest};
use crate::weighted::WeightedConnections;

mod policy;
mod source;
mod sources;
pub use policy::DownloadPolicy;
use source::{Source, SourcePriority, SourceResources, source_failure};
use sources::ordered_sources;

/// The scheduler and shared resources for full and ranged file transfers.
pub struct DownloadEngine {
    policy: DownloadPolicy,
    resources: TransferResources,
    hosts: Quotas<String>,
    destinations: Quotas<PathBuf>,
    connection_shares: [WeightedConnections; 2],
}

impl Default for DownloadEngine {
    fn default() -> Self {
        Self::new(DownloadPolicy::default())
    }
}

impl DownloadEngine {
    /// A policy instance whose jobs share connection, buffer and bandwidth quotas.
    pub fn new(policy: DownloadPolicy) -> Self {
        Self {
            resources: TransferResources::new(
                policy.connections,
                policy.buffer_bytes,
                policy.bytes_per_second,
            ),
            hosts: Quotas::default(),
            destinations: Quotas::default(),
            connection_shares: std::array::from_fn(|_| {
                WeightedConnections::new(policy.connections.get(), policy.min_split.get())
            }),
            policy,
        }
    }

    /// The shared scheduler every desktop and converter transfer runs through.
    pub fn shared() -> &'static Self {
        static SHARED_ENGINE: LazyLock<DownloadEngine> = LazyLock::new(DownloadEngine::default);
        &SHARED_ENGINE
    }

    /// Changes global connection admission immediately for queued jobs.
    pub fn set_connection_limit(&self, limit: NonZeroUsize) {
        self.resources.set_connection_limit(limit);
        for lane in &self.connection_shares {
            lane.set_limit(limit.get());
        }
    }

    /// `None` removes the shared bandwidth cap immediately.
    pub fn set_speed_limit(&self, limit: Option<NonZeroU64>) {
        self.resources.set_speed_limit(limit);
    }

    /// Takes a snapshot of active connections and received bytes.
    pub fn stats(&self) -> TransferStats {
        let (active_connections, connection_limit) = self.resources.connection_usage();
        TransferStats {
            active_connections,
            connection_limit,
            connections_per_file: self.policy.connections_per_file.get(),
            protocol: self.policy.protocol,
            bytes_received: self.resources.bytes_received(),
        }
    }

    /// Reuses a verified file or tries its sources and promotes a verified transfer.
    ///
    /// Retry delays require a Tokio time driver.
    pub async fn download(
        &self,
        network: &impl Network,
        job: DownloadJob<'_>,
    ) -> Result<(), String> {
        self.download_job(network, job, None, pending(), || true, &Arc::default())
            .await
            .map_err(|error| error.to_string())
    }

    /// Applies additional integrity checks to cached files and each source before promotion.
    ///
    /// The verifier starts at byte zero and signals a mismatch with `InvalidData`.
    pub async fn download_verified(
        &self,
        network: &impl Network,
        job: DownloadJob<'_>,
        verify: impl Fn(&mut File) -> io::Result<()> + Send + Sync + 'static,
    ) -> Result<(), String> {
        let verify: Verification = Arc::new(verify);
        self.download_job(
            network,
            job,
            Some(&verify),
            pending(),
            || true,
            &Arc::default(),
        )
        .await
        .map_err(|error| error.to_string())
    }

    /// Downloads one job, checking `digest` too, until `cancelled` resolves.
    ///
    /// `begin_commit` decides at the last moment whether the staged file may
    /// replace its destination, and `written` counts the bytes received.
    pub async fn download_cancellable(
        &self,
        network: &impl Network,
        job: DownloadJob<'_>,
        digest: Option<ExtraDigest>,
        cancelled: impl Future<Output = ()>,
        begin_commit: impl FnOnce() -> bool,
        written: &Arc<AtomicU64>,
    ) -> Result<(), DownloadFailure> {
        let verify = digest.map(crate::verify::extra_digest);
        self.download_job(
            network,
            job,
            verify.as_ref(),
            cancelled,
            begin_commit,
            written,
        )
        .await
    }

    pub(crate) async fn download_job(
        &self,
        network: &impl Network,
        job: DownloadJob<'_>,
        verify: Option<&Verification>,
        cancelled: impl Future<Output = ()>,
        begin_commit: impl FnOnce() -> bool,
        written: &Arc<AtomicU64>,
    ) -> Result<(), DownloadFailure> {
        let mut cancelled = std::pin::pin!(cancelled);
        let path = std::path::absolute(job.destination).map_err(|error| error.to_string())?;
        let exclusive = self.destinations.for_key(path, NonZeroUsize::MIN);
        let lease = tokio::select! {
            biased;
            () = &mut cancelled => return Err(cancelled_error()),
            lease = exclusive.acquire() => lease,
        };
        let staged = until_cancelled(self.prepare(network, job, verify, written), cancelled)
            .await
            .ok_or_else(cancelled_error)??;
        if !begin_commit() {
            return Err(cancelled_error());
        }
        let Some(staging) = staged else { return Ok(()) };
        let destination = job.destination.to_owned();
        blocking(move || {
            let _lease = lease;
            staging.commit(&destination)
        })
        .await
        .map_err(|error| TransferError::Disk(error).to_string().into())
    }

    async fn prepare(
        &self,
        network: &impl Network,
        job: DownloadJob<'_>,
        verify: Option<&Verification>,
        written: &Arc<AtomicU64>,
    ) -> Result<Option<AtomicFile>, DownloadFailure> {
        if already_verified(job, verify)
            .await
            .map_err(|error| error.to_string())?
        {
            return Ok(None);
        }
        self.try_sources(network, job, verify, written)
            .await
            .map(Some)
    }

    async fn try_sources(
        &self,
        network: &impl Network,
        job: DownloadJob<'_>,
        verify: Option<&Verification>,
        written: &Arc<AtomicU64>,
    ) -> Result<AtomicFile, DownloadFailure> {
        let mut sources: Vec<_> = ordered_sources(network, job.sources, has_digest(job, verify))
            .into_iter()
            .map(|url| Source::new(url, job))
            .collect();
        let resources = SourceResources::new(
            &self.policy,
            &self.resources,
            &self.hosts,
            &self.connection_shares,
        );
        let mut wait = WaitBudget::default();
        while let Some(source) = self.ready_source(&mut sources, &mut wait).await {
            let error = match source
                .attempt(&resources, network, job, verify, &mut wait, written)
                .await
            {
                Ok(staging) => return Ok(staging),
                Err(error @ TransferError::Disk(_)) => return Err(error.to_string().into()),
                Err(error) => error,
            };
            source.failed(error);
        }
        Err(source_failure(&sources, job.sources))
    }

    async fn ready_source<'a, 'url>(
        &self,
        sources: &'a mut [Source<'url>],
        wait: &mut WaitBudget,
    ) -> Option<&'a mut Source<'url>> {
        let (mut index, mut priority) = self.next_candidate(sources)?;
        while !sources[index].ready(priority, wait).await {
            (index, priority) = self.next_candidate(sources)?;
        }
        Some(&mut sources[index])
    }

    fn next_candidate(&self, sources: &[Source<'_>]) -> Option<(usize, SourcePriority)> {
        sources
            .iter()
            .enumerate()
            .filter_map(|(index, source)| Some((index, source.priority(&self.resources)?)))
            .min_by_key(|(_, priority)| (priority.delay, priority.used))
    }
}

fn cancelled_error() -> DownloadFailure {
    DownloadFailure::Cancelled
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/download_engine/src/engine.rs"]
mod tests;
