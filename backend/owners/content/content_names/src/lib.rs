// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Bilingual names and curated project identities over the processed names database.

#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

use axlauncher_domain::content::{Platform, ProjectRef};
use axlauncher_storage::{DataDir, DataPath, Document};
use unicode_normalization::UnicodeNormalization;

mod database;
pub use database::NameIndexError;

const MAX_AMBIGUOUS: usize = 20;
const MAX_SEGMENT_BYTES: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Abbreviation,
    Name,
    ChinesePrefix,
    Tag,
    Contains,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names<'a> {
    zh: Option<&'a str>,
    en: Option<&'a str>,
}

impl<'a> Names<'a> {
    pub fn zh(self) -> Option<&'a str> {
        self.zh
    }
    pub fn en(self) -> Option<&'a str> {
        self.en
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit<'a> {
    project: &'a ProjectRef,
    names: Names<'a>,
    tier: Tier,
}

impl<'a> Hit<'a> {
    pub fn project(self) -> &'a ProjectRef {
        self.project
    }
    pub fn names(self) -> Names<'a> {
        self.names
    }
    pub fn tier(self) -> Tier {
        self.tier
    }
}

struct Row {
    zh_name: Option<String>,
    en_name: Option<String>,
    zh: String,
    en: String,
    aliases: Vec<String>,
    tags: Vec<String>,
}

impl Row {
    fn names(&self) -> Names<'_> {
        Names {
            zh: self.zh_name.as_deref(),
            en: self.en_name.as_deref(),
        }
    }
}

#[derive(Default)]
pub struct NameIndex {
    rows: BTreeMap<ProjectRef, Vec<Row>>,
    counterparts: BTreeMap<ProjectRef, BTreeSet<ProjectRef>>,
    terms: BTreeSet<String>,
}

static INDEXES: LazyLock<Mutex<HashMap<PathBuf, Arc<NameIndex>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

impl NameIndex {
    /// Extracts and opens the versioned read-only database in the launcher cache.
    pub fn embedded(data: &DataDir) -> Result<Arc<Self>, NameIndexError> {
        let cache = data.path(DataPath::Cache);
        let path = Document::ContentNamesIndex.path(cache);
        let mut indexes = INDEXES.lock().map_err(|_| NameIndexError::Lock)?;
        if let Some(index) = indexes.get(&path) {
            return Ok(Arc::clone(index));
        }
        let _guard = Document::ContentNamesIndex.lock(cache)?;
        database::prepare_database(&path)?;
        let index = Arc::new(Self::open(&path)?);
        indexes.insert(path, Arc::clone(&index));
        Ok(index)
    }

    fn add_row(&mut self, project: ProjectRef, row: Row) {
        self.terms.extend(row.terms().cloned());
        self.rows.entry(project).or_default().push(row);
    }

    fn add_pair(&mut self, modern: ProjectRef, forge: ProjectRef) -> Result<(), NameIndexError> {
        if modern.platform() != Some(Platform::Modrinth)
            || forge.platform() != Some(Platform::CurseForge)
            || !self.rows.contains_key(&modern)
            || !self.rows.contains_key(&forge)
        {
            return Err(NameIndexError::InvalidData);
        }
        self.counterparts
            .entry(modern.clone())
            .or_default()
            .insert(forge.clone());
        self.counterparts.entry(forge).or_default().insert(modern);
        Ok(())
    }

    /// Bilingual names for a provider project.
    pub fn names(&self, project: &ProjectRef) -> Option<Names<'_>> {
        self.rows.get(project)?.first().map(Row::names)
    }

    /// Curated equivalents verified or paired by the input data.
    pub fn counterparts(&self, project: &ProjectRef) -> impl Iterator<Item = &ProjectRef> {
        self.counterparts.get(project).into_iter().flatten()
    }

    /// Each curated Modrinth and CurseForge pair appears once.
    pub fn pairs(&self) -> impl Iterator<Item = (&ProjectRef, &ProjectRef)> {
        self.counterparts
            .iter()
            .filter(|(project, _)| project.platform() == Some(Platform::Modrinth))
            .flat_map(|(modern, forge)| forge.iter().map(move |forge| (modern, forge)))
    }

    /// Best matching project per reference, with a bounded ambiguous abbreviation tier.
    pub fn search(&self, query: &str, provider: Option<Platform>) -> Vec<Hit<'_>> {
        let segments = self
            .segment(query)
            .into_iter()
            .map(normalize)
            .filter(|segment| !segment.is_empty())
            .collect::<Vec<_>>();
        let query = normalize(query);
        if query.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<_> = self
            .rows
            .iter()
            .filter(|(project, _)| {
                provider.is_none_or(|provider| project.platform() == Some(provider))
            })
            .filter_map(|(project, rows)| best_match(&query, &segments, project, rows))
            .collect();
        hits.sort_by_key(|hit| (hit.tier, hit.project));
        let mut abbreviations = 0;
        hits.retain(|hit| {
            let abbreviation = hit.tier == Tier::Abbreviation;
            abbreviations += usize::from(abbreviation);
            !abbreviation || abbreviations <= MAX_AMBIGUOUS
        });
        hits
    }

    /// Prefix suggestions use the same ranking as catalog search.
    pub fn suggest(&self, query: &str, provider: Option<Platform>, limit: usize) -> Vec<Hit<'_>> {
        self.search(query, provider)
            .into_iter()
            .take(limit)
            .collect()
    }

    /// Rewrites unambiguous recognized names and abbreviations for provider text search.
    pub fn rewrite(&self, query: &str) -> String {
        self.segment(query)
            .into_iter()
            .map(|segment| {
                let names = self
                    .search(segment, None)
                    .into_iter()
                    .filter(|hit| matches!(hit.tier(), Tier::Abbreviation | Tier::Name))
                    .filter_map(|hit| hit.names().en())
                    .collect::<BTreeSet<_>>();
                names
                    .first()
                    .copied()
                    .filter(|_| names.len() == 1)
                    .unwrap_or(segment)
            })
            .fold(String::new(), append_query_segment)
    }

    /// Splits a mixed search at known aliases for the remote query rewrite.
    pub fn segment<'query>(&self, query: &'query str) -> Vec<&'query str> {
        if query.len() > MAX_SEGMENT_BYTES {
            return query.split_whitespace().collect();
        }
        query
            .split_whitespace()
            .flat_map(|word| self.segment_word(word))
            .collect()
    }

    fn segment_word<'query>(&self, mut word: &'query str) -> Vec<&'query str> {
        let mut segments = Vec::new();
        while !word.is_empty() {
            let length = self.longest_segment(word).unwrap_or(word.len());
            let (segment, remaining) = word.split_at(length);
            segments.push(segment);
            word = remaining;
        }
        segments
    }

    fn longest_segment(&self, word: &str) -> Option<usize> {
        word.char_indices()
            .map(|(offset, _)| offset)
            .filter(|offset| *offset != 0)
            .chain(std::iter::once(word.len()))
            .rev()
            .find(|offset| self.is_known_segment(&word[..*offset]))
    }

    fn is_known_segment(&self, word: &str) -> bool {
        let word = normalize(word);
        !word.is_empty() && self.terms.contains(&word)
    }
}

fn append_query_segment(mut query: String, segment: &str) -> String {
    if !query.is_empty() {
        query.push(char::from(32));
    }
    query.push_str(segment);
    query
}

impl Row {
    fn new(zh: String, en: String, aliases: &str, tags: &str) -> Self {
        Self {
            zh: normalize(&zh),
            en: normalize(&en),
            zh_name: (!zh.is_empty()).then_some(zh),
            en_name: (!en.is_empty()).then_some(en),
            aliases: aliases
                .split(['/', '|', ',', '，'])
                .map(normalize)
                .filter(|alias| !alias.is_empty())
                .collect(),
            tags: tags
                .split('|')
                .map(normalize)
                .filter(|tag| !tag.is_empty())
                .collect(),
        }
    }

    fn terms(&self) -> impl Iterator<Item = &String> {
        [&self.zh, &self.en]
            .into_iter()
            .chain(&self.aliases)
            .chain(&self.tags)
            .filter(|value| !value.is_empty())
    }

    fn matching_tier(&self, query: &str) -> Option<Tier> {
        if self.aliases.iter().any(|alias| alias == query) {
            return Some(Tier::Abbreviation);
        }
        if self.zh == query || self.en == query {
            return Some(Tier::Name);
        }
        if self.zh.starts_with(query) {
            return Some(Tier::ChinesePrefix);
        }
        if self.tags.iter().any(|tag| tag == query) {
            return Some(Tier::Tag);
        }
        (self.zh.contains(query) || self.en.contains(query)).then_some(Tier::Contains)
    }
}

fn best_match<'a>(
    query: &str,
    segments: &[String],
    project: &'a ProjectRef,
    rows: &'a [Row],
) -> Option<Hit<'a>> {
    rows.iter()
        .filter_map(|row| {
            Some(Hit {
                project,
                names: row.names(),
                tier: row
                    .matching_tier(query)
                    .or_else(|| mixed_tier(row, segments))?,
            })
        })
        .min_by_key(|hit| hit.tier)
}

fn mixed_tier(row: &Row, segments: &[String]) -> Option<Tier> {
    if segments.len() < 2 {
        return None;
    }
    segments
        .iter()
        .map(|segment| row.matching_tier(segment))
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max()
}

fn normalize(value: &str) -> String {
    value
        .nfkc()
        .flat_map(char::to_lowercase)
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

#[cfg(test)]
#[path = "../../../../../tests/backend/owners/content/content_names/src/lib.rs"]
mod tests;
