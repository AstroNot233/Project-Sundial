use std::collections::{BTreeMap, BTreeSet};

use axlauncher_spi::modrinth::{
    Batch, BulkUpdate, CatalogError, HashAlgorithm, HashBatch, IndividualUpdate, IndividualUpdates,
    Member, Organization, Project, ProjectKey, TeamId, UpdateFilters, Version, VersionId,
};

use super::DesktopModrinth;

impl DesktopModrinth {
    pub async fn teams_batched(&self, ids: &[TeamId]) -> Result<Vec<Vec<Member>>, CatalogError> {
        let _lease = self.hold();
        collect_batches(ids, async |batch| self.teams(batch).await).await
    }

    pub async fn get_organizations_batched(
        &self,
        keys: &[ProjectKey],
    ) -> Result<Vec<Organization>, CatalogError> {
        let _lease = self.hold();
        collect_batches(keys, async |batch| self.get_organizations(batch).await).await
    }

    /// Project details for an arbitrarily sized list of IDs or slugs.
    pub async fn get_projects_batched(
        &self,
        keys: &[ProjectKey],
    ) -> Result<Vec<Project>, CatalogError> {
        let _lease = self.hold();
        collect_batches(keys, async |batch| self.get_projects(batch).await).await
    }

    /// Version details for an arbitrarily sized list of IDs.
    pub async fn get_versions_batched(
        &self,
        ids: &[VersionId],
    ) -> Result<Vec<Version>, CatalogError> {
        let _lease = self.hold();
        collect_batches(ids, async |batch| self.get_versions(batch).await).await
    }

    /// Project details keyed by the matched file hashes.
    pub async fn projects_by_hash_batched(
        &self,
        algorithm: HashAlgorithm,
        hashes: &[String],
    ) -> Result<BTreeMap<String, Project>, CatalogError> {
        self.hash_batches(algorithm, hashes, async |batch| {
            self.projects_by_hash(batch).await
        })
        .await
    }

    /// Published versions keyed by the matched file hashes.
    pub async fn versions_by_hash_batched(
        &self,
        algorithm: HashAlgorithm,
        hashes: &[String],
    ) -> Result<BTreeMap<String, Version>, CatalogError> {
        self.hash_batches(algorithm, hashes, async |batch| {
            self.versions_by_hash(batch).await
        })
        .await
    }

    /// Latest compatible versions under the same filters for every requested hash.
    pub async fn latest_versions_by_hash_batched(
        &self,
        algorithm: HashAlgorithm,
        hashes: &[String],
        filters: &UpdateFilters,
    ) -> Result<BTreeMap<String, Version>, CatalogError> {
        self.hash_batches(algorithm, hashes, async |batch| {
            self.latest_versions_by_hash(BulkUpdate {
                hashes: batch,
                filters: filters.clone(),
            })
            .await
        })
        .await
    }

    /// All compatible versions under the same filters for every requested hash.
    pub async fn all_matching_updates_batched(
        &self,
        algorithm: HashAlgorithm,
        hashes: &[String],
        filters: &UpdateFilters,
    ) -> Result<BTreeMap<String, Vec<Version>>, CatalogError> {
        self.hash_batches(algorithm, hashes, async |batch| {
            self.all_matching_updates(BulkUpdate {
                hashes: batch,
                filters: filters.clone(),
            })
            .await
        })
        .await
    }

    /// Latest compatible versions with separate filters for each requested hash.
    /// Hashes must be unique because the response is keyed by hash.
    pub async fn individual_updates_batched(
        &self,
        algorithm: HashAlgorithm,
        updates: &[IndividualUpdate],
    ) -> Result<BTreeMap<String, Version>, CatalogError> {
        let mut seen = BTreeSet::new();
        if updates.iter().any(|update| {
            !algorithm.accepts(&update.hash) || !seen.insert(update.hash.to_ascii_lowercase())
        }) {
            return Err(CatalogError::InvalidRequest);
        }
        let _lease = self.hold();
        collect_batches(updates, async |hashes| {
            self.individual_updates(IndividualUpdates { algorithm, hashes })
                .await
        })
        .await
    }

    async fn hash_batches<T>(
        &self,
        algorithm: HashAlgorithm,
        hashes: &[String],
        mut lookup: impl AsyncFnMut(HashBatch) -> Result<BTreeMap<String, T>, CatalogError>,
    ) -> Result<BTreeMap<String, T>, CatalogError> {
        if hashes.iter().any(|hash| !algorithm.accepts(hash)) {
            return Err(CatalogError::InvalidRequest);
        }
        let _lease = self.hold();
        collect_batches(hashes, async |hashes| {
            lookup(HashBatch { algorithm, hashes }).await
        })
        .await
    }
}

async fn collect_batches<T, Response, Results>(
    items: &[T],
    mut lookup: impl AsyncFnMut(Batch<T>) -> Result<Response, CatalogError>,
) -> Result<Results, CatalogError>
where
    T: Clone,
    Response: IntoIterator,
    Results: Default + Extend<Response::Item>,
{
    let mut results = Results::default();
    for chunk in items.chunks(Batch::<T>::LIMIT) {
        results.extend(lookup(Batch::new(chunk.to_vec())?).await?);
    }
    Ok(results)
}

#[cfg(test)]
#[path = "../../../../../tests/backend/workers/host/src/workers/modrinth_batches.rs"]
mod tests;
