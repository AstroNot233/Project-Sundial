// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::num::{NonZeroU64, NonZeroUsize};

use axlauncher_download_spi::{DEFAULT_CONCURRENCY, DEFAULT_FILE_CONNECTIONS};
use axlauncher_network_spi::DownloadProtocol;

const DEFAULT_BUFFER_BUDGET: NonZeroUsize = NonZeroUsize::new(16 * 1024 * 1024).unwrap();

const DEFAULT_MIN_SPLIT: NonZeroU64 = NonZeroU64::new(512 * 1024).unwrap();

/// Limits shared by all transfers performed by one engine.
#[derive(Debug, Clone, Copy)]
pub struct DownloadPolicy {
    pub connections: NonZeroUsize,
    pub connections_per_host: NonZeroUsize,
    pub connections_per_file: NonZeroUsize,
    /// Smallest split part, with at least two seconds of work kept at the observed speed.
    pub min_split: NonZeroU64,
    pub buffer_bytes: NonZeroUsize,
    pub bytes_per_second: Option<NonZeroU64>,
    pub protocol: DownloadProtocol,
}

impl Default for DownloadPolicy {
    fn default() -> Self {
        Self {
            connections: NonZeroUsize::new(DEFAULT_CONCURRENCY).unwrap(),
            connections_per_host: NonZeroUsize::MAX,
            connections_per_file: NonZeroUsize::new(DEFAULT_FILE_CONNECTIONS).unwrap(),
            min_split: DEFAULT_MIN_SPLIT,
            buffer_bytes: DEFAULT_BUFFER_BUDGET,
            bytes_per_second: None,
            protocol: DownloadProtocol::default(),
        }
    }
}
