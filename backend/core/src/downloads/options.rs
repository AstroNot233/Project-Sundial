// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop transfer routes and metadata network configuration.

use std::sync::{Mutex, PoisonError};

use axlauncher_network::{
    DnsResolution, MirrorHosts, MirrorPreference, MirrorSettings, ReqwestNetwork,
};
use axlauncher_network_spi::ServiceHost;
use axlauncher_state::SourcePreference;

/// The provider for the current routes, reused so metadata keeps warm connections.
///
/// A settings change produces a different key, so the next request rebuilds it.
static NETWORK: Mutex<Option<CachedNetwork>> = Mutex::new(None);

struct CachedNetwork {
    mirrors: MirrorSettings,
    dns: DnsResolution,
    network: ReqwestNetwork,
}

/// Provider routes used by desktop downloads and metadata.
#[derive(Clone)]
pub struct DownloadOptions {
    mirrors: MirrorSettings,
}

impl DownloadOptions {
    pub(in crate::desktop) fn from_preferences(
        metadata: SourcePreference,
        files: SourcePreference,
        maven_central: SourcePreference,
    ) -> Self {
        let mirrors = MirrorSettings {
            metadata: mirror_preference(metadata),
            files: mirror_preference(files),
            maven_central: mirror_preference(maven_central),
            hosts: MirrorHosts {
                bmclapi: Some(service_host("bmclapi2.bangbang93.com")),
                mcim: Some(service_host("mod.mcimirror.top")),
                aliyun: Some(service_host("maven.aliyun.com")),
            },
        };
        Self { mirrors }
    }

    pub(in crate::desktop) fn mirrors(&self) -> MirrorSettings {
        self.mirrors.clone()
    }

    pub(in crate::desktop) fn network(&self) -> Result<ReqwestNetwork, String> {
        let dns = axlauncher_worker::dns_resolution();
        let mut cached = NETWORK.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = cached
            .as_ref()
            .filter(|cached| cached.dns == dns && cached.mirrors == self.mirrors)
        {
            return Ok(cached.network.clone());
        }
        let network = ReqwestNetwork::desktop_with_mirrors(self.mirrors.clone(), dns)
            .map_err(|error| error.to_string())?;
        *cached = Some(CachedNetwork {
            mirrors: self.mirrors.clone(),
            dns,
            network: network.clone(),
        });
        Ok(network)
    }
}

fn mirror_preference(preference: SourcePreference) -> MirrorPreference {
    match preference {
        SourcePreference::Auto => MirrorPreference::Auto,
        SourcePreference::OfficialOnly => MirrorPreference::OfficialOnly,
        SourcePreference::MirrorPreferred => MirrorPreference::MirrorPreferred,
    }
}

fn service_host(host: &str) -> ServiceHost {
    ServiceHost::parse(host).unwrap_or_else(|| {
        axlauncher_observability::fatal("Invalid built-in download host");
        std::process::abort()
    })
}
