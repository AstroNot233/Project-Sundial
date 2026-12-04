// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop transfer routes and metadata network configuration.

use axlauncher_network::{MirrorHosts, MirrorPreference, MirrorSettings, ReqwestNetwork};
use axlauncher_network_spi::{Network, ServiceHost};
use axlauncher_state::SourcePreference;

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

    pub(in crate::desktop) fn network(&self) -> Result<impl Network + Clone + use<>, String> {
        ReqwestNetwork::desktop_with_mirrors(
            self.mirrors.clone(),
            axlauncher_worker::dns_resolution(),
        )
        .map_err(|error| error.to_string())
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
