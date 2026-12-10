// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Desktop entry point for public Modrinth catalog lookups.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use axlauncher_content_catalog::modrinth::Catalog;
use axlauncher_observability::{Metrics, metric};
use axlauncher_spi::modrinth::*;
use tracing::Instrument;

static CATALOG: LazyLock<Catalog> = LazyLock::new(Catalog::public);
/// The provider's cooldown hint applies to every later lookup.
static COOLDOWN: tokio::sync::Mutex<Option<Instant>> = tokio::sync::Mutex::const_new(None);

/// Catalog access through the shared in-process Modrinth client.
#[derive(Clone, Copy, Default)]
pub struct DesktopModrinth;

impl DesktopModrinth {
    pub async fn search(&self, search: Search) -> Result<SearchResult, CatalogError> {
        match self.execute(Operation::Search(search)).await? {
            Payload::Search(page) => Ok(SearchResult::Offset(page)),
            Payload::ModernSearch(page) => Ok(SearchResult::Pages(page)),
            _ => Err(CatalogError::InvalidResponse),
        }
    }

    pub async fn get_project(&self, key: ProjectKey) -> Result<Project, CatalogError> {
        match self.execute(Operation::Project(key)).await? {
            Payload::Project(project) => Ok(*project),
            _ => Err(CatalogError::InvalidResponse),
        }
    }

    async fn execute(&self, operation: Operation) -> Result<Payload, CatalogError> {
        operation.validate()?;
        if !crate::desktop::system_access::enabled() {
            return Err(CatalogError::Transport);
        }
        let started = Instant::now();
        let metrics = Metrics::global();
        metrics.counter(metric::NETWORK_REQUESTS).inc();
        let span = tracing::info_span!("modrinth.request");
        let result = execute_with_cooldown(&COOLDOWN, async {
            CATALOG.lookup(operation).await.into_parts()
        })
        .instrument(span)
        .await;
        metrics
            .histogram(metric::NETWORK_DURATION)
            .observe(started.elapsed());
        if result.is_err() {
            metrics.counter(metric::NETWORK_FAILURES).inc();
        }
        result
    }
}

macro_rules! public_lookups {
    ($($method:ident($($arg:ident: $input:ty),*) -> $output:ty = $operation:expr => $payload:ident;)*) => {
        impl DesktopModrinth {
            $(pub async fn $method(&self, $($arg: $input),*) -> Result<$output, CatalogError> {
                match self.execute($operation).await? {
                    Payload::$payload(result) => Ok(result),
                    _ => Err(CatalogError::InvalidResponse),
                }
            })*
        }
    };
}

type ByHash<T> = std::collections::BTreeMap<String, T>;

public_lookups! {
    get_projects(keys: Batch<ProjectKey>) -> Vec<Project> = Operation::Projects(keys) => Projects;
    random_projects(count: u8) -> Vec<Project> = Operation::RandomProjects(count) => Projects;
    check_project(key: ProjectKey) -> ProjectCheck = Operation::CheckProject(key) => ProjectCheck;
    project_dependencies(key: ProjectKey) -> Dependencies = Operation::Dependencies(key) => Dependencies;
    list_versions(query: ProjectVersions) -> Vec<Version> = Operation::Versions(query) => Versions;
    get_version(id: VersionId) -> Version = Operation::Version(id) => Version;
    get_project_version(key: ProjectKey, version: VersionKey) -> Version = Operation::ProjectVersion(key, version) => Version;
    get_versions(ids: Batch<VersionId>) -> Vec<Version> = Operation::BatchVersions(ids) => Versions;
    find_versions(query: VersionSearch) -> Vec<Version> = Operation::FindVersions(query) => Versions;
    version_by_hash(hash: HashLookup) -> Version = Operation::FileVersion(hash) => Version;
    file_location(hash: HashLookup) -> Redirect = Operation::FileDownload(hash) => Download;
    latest_version_by_hash(hash: HashLookup, filters: UpdateFilters) -> Version = Operation::FileUpdate(hash, filters) => Version;
    projects_by_hash(hashes: HashBatch) -> ByHash<Project> = Operation::ProjectsByHash(hashes) => ProjectsByHash;
    versions_by_hash(hashes: HashBatch) -> ByHash<Version> = Operation::VersionsByHash(hashes) => VersionsByHash;
    latest_versions_by_hash(query: BulkUpdate) -> ByHash<Version> = Operation::UpdatesByHash(query) => VersionsByHash;
    all_matching_updates(query: BulkUpdate) -> ByHash<Vec<Version>> = Operation::AllUpdatesByHash(query) => UpdatesByHash;
    individual_updates(query: IndividualUpdates) -> ByHash<Version> = Operation::IndividualUpdates(query) => VersionsByHash;
    get_user(key: UserKey) -> User = Operation::User(key) => User;
    get_users(keys: Batch<UserKey>) -> Vec<User> = Operation::Users(keys) => Users;
    search_users(query: String) -> Vec<UserHit> = Operation::SearchUsers(query) => SearchUsers;
    user_projects(key: UserKey) -> Vec<Project> = Operation::UserProjects(key) => Projects;
    user_all_projects(key: UserKey) -> AllProjects = Operation::UserAllProjects(key) => AllProjects;
    project_members(key: ProjectKey) -> Vec<Member> = Operation::ProjectMembers(key) => Members;
    team_members(id: TeamId) -> Vec<Member> = Operation::TeamMembers(id) => Members;
    teams(ids: Batch<TeamId>) -> Vec<Vec<Member>> = Operation::Teams(ids) => Teams;
    get_organization(key: ProjectKey) -> Organization = Operation::Organization(key) => Organization;
    get_organizations(keys: Batch<ProjectKey>) -> Vec<Organization> = Operation::Organizations(keys) => Organizations;
    project_organization(key: ProjectKey) -> Organization = Operation::ProjectOrganization(key) => Organization;
    organization_projects(key: ProjectKey) -> Vec<ModernProject> = Operation::OrganizationProjects(key) => OrganizationProjects;
    organization_members(key: ProjectKey) -> Vec<Member> = Operation::OrganizationMembers(key) => Members;
    user_organizations(key: UserKey) -> Vec<Organization> = Operation::UserOrganizations(key) => Organizations;
    get_collection(id: CollectionId) -> Collection = Operation::Collection(id) => Collection;
    get_collections(ids: Batch<CollectionId>) -> Vec<Collection> = Operation::Collections(ids) => Collections;
    user_collections(key: UserKey) -> Vec<Collection> = Operation::UserCollections(key) => Collections;
    project_disclosures(key: ProjectKey) -> Disclosures = Operation::Disclosures(key) => Disclosures;
    categories() -> Vec<Category> = Operation::Tags(Tags::Categories) => Categories;
    loaders() -> Vec<Loader> = Operation::Tags(Tags::Loaders) => Loaders;
    game_versions(filter: GameVersionFilter) -> Vec<GameVersion> = Operation::GameVersions(filter) => GameVersions;
    licenses() -> Vec<License> = Operation::Tags(Tags::Licenses) => Licenses;
    license_text(id: LicenseId) -> LicenseText = Operation::License(id) => LicenseText;
    donation_platforms() -> Vec<DonationPlatform> = Operation::Tags(Tags::DonationPlatforms) => DonationPlatforms;
    link_platforms() -> Vec<LinkPlatform> = Operation::Tags(Tags::LinkPlatforms) => LinkPlatforms;
    report_types() -> Vec<String> = Operation::Tags(Tags::ReportTypes) => TagNames;
    project_types() -> Vec<String> = Operation::Tags(Tags::ProjectTypes) => TagNames;
    side_types() -> Vec<String> = Operation::Tags(Tags::SideTypes) => TagNames;
    loader_values(query: LoaderFieldQuery) -> Vec<LoaderValue> = Operation::LoaderField(query) => LoaderValues;
    forge_updates(key: ProjectKey, loader: ForgeLoader) -> ForgeUpdates = Operation::ForgeUpdates(key, loader) => ForgeUpdates;
    statistics() -> Statistics = Operation::Statistics => Statistics;
    analytics_events() -> Vec<AnalyticsEvent> = Operation::AnalyticsEvents => AnalyticsEvents;
    payment_methods(country: Option<CountryCode>) -> Vec<PaymentMethod> = Operation::PaymentMethods(country) => PaymentMethods;
    platform_revenue(range: RevenueRange) -> PlatformRevenue = Operation::PlatformRevenue(range) => PlatformRevenue;
    maven_metadata(key: ProjectKey) -> MavenResult<MavenMetadata> = Operation::MavenMetadata(key) => MavenMetadata;
    maven_artifact(coordinate: MavenCoordinate) -> MavenResult<MavenPom> = Operation::MavenArtifact(coordinate) => MavenArtifact;
    maven_head(coordinate: MavenCoordinate) -> MavenResult<()> = Operation::MavenHead(coordinate) => MavenHead;
    maven_hash(coordinate: MavenCoordinate, algorithm: HashAlgorithm) -> MavenResult<String> = Operation::MavenHash(coordinate, algorithm) => MavenHash;
}

async fn execute_with_cooldown(
    cooldown: &tokio::sync::Mutex<Option<Instant>>,
    request: impl Future<Output = (Option<u32>, Result<Payload, CatalogError>)>,
) -> Result<Payload, CatalogError> {
    let deadline = *cooldown.lock().await;
    check_cooldown(deadline, Instant::now())?;
    let (delay, result) = request.await;
    if let Some(seconds) = delay {
        let retry_at = Instant::now() + Duration::from_secs(seconds.into());
        let mut deadline = cooldown.lock().await;
        *deadline = (*deadline).max(Some(retry_at));
    }
    result
}

fn check_cooldown(cooldown: Option<Instant>, now: Instant) -> Result<(), CatalogError> {
    if let Some(until) = cooldown.filter(|until| *until > now) {
        let remaining = until - now;
        let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
        return Err(CatalogError::RateLimited {
            retry_after_seconds: u32::try_from(seconds).unwrap_or(u32::MAX),
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/modrinth_service.rs"]
mod tests;
