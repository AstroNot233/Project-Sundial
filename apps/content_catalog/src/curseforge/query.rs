use axlauncher_spi::curseforge::CatalogError;
use serde::Deserialize;
use url::{Url, form_urlencoded::Serializer};

const MAX_PAGE_SIZE: u8 = 50;
const MAX_RESULT_WINDOW: u32 = 10_000;
const MAX_QUERY_BYTES: usize = 512;
const MAX_SEARCH_CATEGORIES: usize = 10;
const MAX_SEARCH_GAME_VERSIONS: usize = 4;

/// A bounded, zero-based page request for search or file listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRequest {
    index: u32,
    size: u8,
}

impl PageRequest {
    pub fn new(index: u32, size: u8) -> Result<Self, CatalogError> {
        if !(1..=MAX_PAGE_SIZE).contains(&size) || index > MAX_RESULT_WINDOW - u32::from(size) {
            return Err(CatalogError::InvalidRequest);
        }
        Ok(Self { index, size })
    }

    pub(super) fn append(self, url: &mut Url) {
        url.query_pairs_mut()
            .append_pair("index", &self.index.to_string())
            .append_pair("pageSize", &self.size.to_string());
    }
}

#[derive(Debug)]
pub struct Search {
    term: String,
    class_id: Option<u32>,
    category_ids: Vec<u32>,
    slug: Option<String>,
    game_versions: Vec<String>,
    game_version_type_id: Option<u32>,
    loader: Option<ModLoaderType>,
    sort: Option<(SearchSort, SortOrder)>,
    page: PageRequest,
}

impl Search {
    /// Searches or browses the Minecraft catalog by downloads unless a sort is specified.
    pub fn new(term: impl Into<String>, page: PageRequest) -> Result<Self, CatalogError> {
        let term = term.into();
        if term.len() > MAX_QUERY_BYTES || term.chars().any(char::is_control) {
            return Err(CatalogError::InvalidRequest);
        }
        Ok(Self {
            term,
            class_id: None,
            category_ids: Vec::new(),
            slug: None,
            game_versions: Vec::new(),
            game_version_type_id: None,
            loader: None,
            sort: None,
            page,
        })
    }

    pub fn with_class(mut self, class_id: u32) -> Result<Self, CatalogError> {
        super::validate_id(class_id)?;
        self.class_id = Some(class_id);
        Ok(self)
    }

    pub fn with_category(self, category_id: u32) -> Result<Self, CatalogError> {
        self.with_categories(vec![category_id])
    }

    /// A search can include up to ten categories.
    pub fn with_categories(mut self, category_ids: Vec<u32>) -> Result<Self, CatalogError> {
        if category_ids.len() > MAX_SEARCH_CATEGORIES || category_ids.contains(&0) {
            return Err(CatalogError::InvalidRequest);
        }
        self.category_ids = category_ids;
        Ok(self)
    }

    pub fn with_slug(mut self, slug: impl Into<String>) -> Result<Self, CatalogError> {
        let slug = slug.into();
        if slug.is_empty()
            || slug.len() > MAX_QUERY_BYTES
            || !slug
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(CatalogError::InvalidRequest);
        }
        self.slug = Some(slug);
        Ok(self)
    }

    pub fn with_game_version(self, version: impl Into<String>) -> Result<Self, CatalogError> {
        self.with_game_versions(vec![version.into()])
    }

    /// A search can include up to four Minecraft versions.
    pub fn with_game_versions(mut self, versions: Vec<String>) -> Result<Self, CatalogError> {
        if versions.len() > MAX_SEARCH_GAME_VERSIONS {
            return Err(CatalogError::InvalidRequest);
        }
        versions
            .iter()
            .try_for_each(|version| validate_game_version(version))?;
        self.game_versions = versions;
        Ok(self)
    }

    pub fn with_game_version_type(mut self, id: u32) -> Result<Self, CatalogError> {
        super::validate_id(id)?;
        self.game_version_type_id = Some(id);
        Ok(self)
    }

    #[must_use]
    pub fn with_loader(mut self, loader: ModLoaderType) -> Self {
        self.loader = Some(loader);
        self
    }

    #[must_use]
    pub fn with_sort(mut self, sort: SearchSort, order: SortOrder) -> Self {
        self.sort = Some((sort, order));
        self
    }

    pub(super) fn page(&self) -> PageRequest {
        self.page
    }

    pub(super) fn append(&self, url: &mut Url, game_id: u32) {
        let mut query = url.query_pairs_mut();
        query.append_pair("gameId", &game_id.to_string());
        let term = self.term.trim();
        if !term.is_empty() {
            query.append_pair("searchFilter", term);
        }
        if let Some(class_id) = self.class_id {
            query.append_pair("classId", &class_id.to_string());
        }
        match self.category_ids.as_slice() {
            [] => {}
            [id] => {
                query.append_pair("categoryId", &id.to_string());
            }
            ids => {
                query.append_pair("categoryIds", &serde_json::json!(ids).to_string());
            }
        }
        if let Some(slug) = &self.slug {
            query.append_pair("slug", slug);
        }
        if self.game_versions.len() > 1 {
            query.append_pair(
                "gameVersions",
                &serde_json::json!(self.game_versions).to_string(),
            );
        }
        let version = match self.game_versions.as_slice() {
            [version] => Some(version.as_str()),
            _ => None,
        };
        append_compatibility(&mut query, version, self.loader);
        if let Some(id) = self.game_version_type_id {
            query.append_pair("gameVersionTypeId", &id.to_string());
        }
        let (sort, order) = self
            .sort
            .unwrap_or((SearchSort::TotalDownloads, SortOrder::Descending));
        query.append_pair("sortField", &(sort as u8).to_string());
        query.append_pair("sortOrder", order.query_value());
        drop(query);
        self.page.append(url);
    }
}

/// Optional filters for the files published by one project.
#[derive(Debug, Clone, Default)]
pub struct FileFilters {
    pub game_version: Option<String>,
    pub loader: Option<ModLoaderType>,
    pub game_version_type_id: Option<u32>,
}

impl FileFilters {
    pub(super) fn append(&self, url: &mut Url) -> Result<(), CatalogError> {
        if let Some(version) = &self.game_version {
            validate_game_version(version)?;
        }
        let mut query = url.query_pairs_mut();
        append_compatibility(&mut query, self.game_version.as_deref(), self.loader);
        if let Some(id) = self.game_version_type_id {
            super::validate_id(id)?;
            query.append_pair("gameVersionTypeId", &id.to_string());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ModLoaderType {
    Any = 0,
    Forge = 1,
    Cauldron = 2,
    LiteLoader = 3,
    Fabric = 4,
    Quilt = 5,
    NeoForge = 6,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SearchSort {
    Featured = 1,
    Popularity = 2,
    LastUpdated = 3,
    Name = 4,
    Author = 5,
    TotalDownloads = 6,
    Category = 7,
    GameVersion = 8,
    EarlyAccess = 9,
    FeaturedReleased = 10,
    ReleasedDate = 11,
    Rating = 12,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum SortOrder {
    Ascending,
    Descending,
}

impl SortOrder {
    fn query_value(self) -> &'static str {
        match self {
            Self::Ascending => "asc",
            Self::Descending => "desc",
        }
    }
}

fn append_compatibility(
    query: &mut Serializer<'_, url::UrlQuery<'_>>,
    version: Option<&str>,
    loader: Option<ModLoaderType>,
) {
    if let Some(version) = version {
        query.append_pair("gameVersion", version);
    }
    if let Some(loader) = loader {
        query.append_pair("modLoaderType", &(loader as u8).to_string());
    }
}

fn validate_game_version(version: &str) -> Result<(), CatalogError> {
    if version.trim().is_empty()
        || version.len() > MAX_QUERY_BYTES
        || version.chars().any(char::is_control)
    {
        return Err(CatalogError::InvalidRequest);
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct Page<T> {
    #[serde(rename = "data")]
    pub items: Vec<T>,
    pagination: Pagination,
}

impl<T> Page<T> {
    /// The results from this page in provider order.
    pub fn into_items(self) -> Vec<T> {
        self.items
    }

    pub fn total_count(&self) -> u32 {
        self.pagination.total_count
    }

    pub fn next_request(&self) -> Option<PageRequest> {
        let pagination = &self.pagination;
        let next = pagination.index.saturating_add(pagination.result_count);
        let remaining = MAX_RESULT_WINDOW
            .min(pagination.total_count)
            .saturating_sub(next);
        let size = u32::from(pagination.page_size).min(remaining) as u8;
        (pagination.result_count != 0)
            .then(|| PageRequest::new(next, size).ok())
            .flatten()
    }

    pub(super) fn into_unique_item(mut self) -> Result<T, CatalogError> {
        if self.total_count() > 1 || self.items.len() > 1 {
            return Err(CatalogError::InvalidResponse);
        }
        self.items.pop().ok_or(CatalogError::NotFound)
    }

    pub(super) fn validate(self, request: PageRequest) -> Result<Self, CatalogError> {
        let pagination = &self.pagination;
        if pagination.index != request.index
            || pagination.page_size != request.size
            || pagination.result_count as usize != self.items.len()
            || pagination.result_count > u32::from(request.size)
        {
            return Err(CatalogError::InvalidResponse);
        }
        Ok(self)
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
    index: u32,
    page_size: u8,
    result_count: u32,
    total_count: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameVersionType {
    pub id: u32,
    pub game_id: u32,
    pub name: String,
    pub slug: String,
}

#[derive(Debug, Deserialize)]
pub struct GameVersions {
    #[serde(rename = "type")]
    pub version_type_id: u32,
    pub versions: Vec<String>,
}
