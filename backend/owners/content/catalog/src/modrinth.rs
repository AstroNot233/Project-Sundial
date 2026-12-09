//! Anonymous lookups against the public Modrinth API.

use std::sync::OnceLock;

use axlauncher_network::metadata::{MetadataError, MetadataHttp};
use url::Url;

mod routes;
pub use axlauncher_spi::modrinth::*;

const API_ORIGIN: &str = "https://api.modrinth.com/";
const USER_AGENT: &str = concat!(
    "Axolotl-Launcher-Project-Sundial/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/Axolotl-Launcher/Project-Sundial)"
);

pub(crate) fn v2_search_url(origin: &Url, search: Search) -> Result<Url, CatalogError> {
    let operation = Operation::Search(search);
    operation.validate()?;
    let (url, _, method) = routes::lookup(origin, &operation)?.into_parts();
    match method {
        axlauncher_network::metadata::MetadataMethod::Get => Ok(url),
        _ => Err(CatalogError::InvalidRequest),
    }
}

/// Uses a bounded, credential-free HTTP client for typed catalog lookups.
pub struct Catalog {
    origin: Url,
    http: OnceLock<Result<MetadataHttp, MetadataError>>,
}

/// A lookup result and the server's cooldown hint for later requests.
pub struct CatalogResponse {
    cooldown_seconds: Option<u32>,
    result: Result<Payload, CatalogError>,
}

impl CatalogResponse {
    pub fn into_parts(self) -> (Option<u32>, Result<Payload, CatalogError>) {
        (self.cooldown_seconds, self.result)
    }
}

impl Catalog {
    /// The official API client initializes its HTTP transport on the first valid lookup.
    pub fn public() -> Self {
        Self {
            origin: Url::parse(API_ORIGIN).expect("Modrinth catalog origin"),
            http: OnceLock::new(),
        }
    }

    /// Runs a public lookup and reports any cooldown the caller should honor.
    pub async fn lookup(&self, operation: Operation) -> CatalogResponse {
        self.fetch(&operation)
            .await
            .unwrap_or_else(|error| CatalogResponse {
                cooldown_seconds: None,
                result: Err(error),
            })
    }

    async fn fetch(&self, operation: &Operation) -> Result<CatalogResponse, CatalogError> {
        operation.validate()?;
        let request = routes::lookup(&self.origin, operation)?;
        let http = self
            .http
            .get_or_init(|| MetadataHttp::desktop(USER_AGENT))
            .as_ref()
            .map_err(|error| classify(*error, None))?;
        let (target, format, method) = request.into_parts();
        let (delay, result) = http
            .send(method, target.clone(), format.accept())
            .await
            .map_err(|error| classify(error, None))?;
        Ok(CatalogResponse {
            cooldown_seconds: delay,
            result: result
                .map_err(|error| classify(error, delay))
                .and_then(|response| format.decode(&target, response)),
        })
    }
}

fn classify(error: MetadataError, delay: Option<u32>) -> CatalogError {
    match error {
        MetadataError::Http(status @ (401 | 403)) => CatalogError::AccessDenied { status },
        MetadataError::Http(404) => CatalogError::NotFound,
        MetadataError::Http(429) => CatalogError::RateLimited {
            retry_after_seconds: delay.unwrap_or_default(),
        },
        MetadataError::Http(status) => CatalogError::Http { status },
        MetadataError::Timeout => CatalogError::Timeout,
        MetadataError::Transport => CatalogError::Transport,
        MetadataError::BodyTooLarge => CatalogError::InvalidResponse,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/catalog/src/modrinth.rs"]
mod tests;
