// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Bilingual names and curated project identities over the processed names table.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::LazyLock;

use axlauncher_domain::content::{Platform, ProjectRef};
use unicode_normalization::UnicodeNormalization;

const HEADER: &str = "zh\ten\tabbr\ttags\tprojects\tpairs";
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTable(usize);

impl fmt::Display for InvalidTable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid content names table at line {}", self.0)
    }
}

impl std::error::Error for InvalidTable {}

struct Row<'data> {
    names: Names<'data>,
    zh: String,
    en: String,
    aliases: Vec<String>,
    tags: Vec<String>,
}

#[derive(Default)]
pub struct NameIndex<'data> {
    rows: BTreeMap<ProjectRef, Vec<Row<'data>>>,
    counterparts: BTreeMap<ProjectRef, BTreeSet<ProjectRef>>,
    terms: BTreeSet<String>,
}

impl NameIndex<'static> {
    /// The bundled content name table, parsed once per process.
    pub fn embedded() -> Result<&'static Self, InvalidTable> {
        static INDEX: LazyLock<Result<NameIndex<'static>, InvalidTable>> =
            LazyLock::new(|| NameIndex::from_tsv(include_str!("../data/names.tsv")));
        INDEX.as_ref().map_err(|error| *error)
    }
}

impl<'data> NameIndex<'data> {
    /// Validated records from a processed UTF-8 names table.
    pub fn from_tsv(table: &'data str) -> Result<Self, InvalidTable> {
        let mut lines = table.lines();
        if lines.next() != Some(HEADER) {
            return Err(InvalidTable(1));
        }
        let mut index = Self::default();
        for (offset, line) in lines.enumerate().filter(|(_, line)| !line.is_empty()) {
            index.add_row(line).ok_or(InvalidTable(offset + 2))?;
        }
        Ok(index)
    }

    fn add_row(&mut self, line: &'data str) -> Option<()> {
        let mut fields = line.split('\t');
        let names = Names {
            zh: named(fields.next()?),
            en: named(fields.next()?),
        };
        let aliases = fields.next()?;
        let tags = fields.next()?;
        let references: BTreeSet<_> = parts(fields.next()?)
            .map(ProjectRef::parse)
            .collect::<Option<_>>()?;
        let pairs = fields.next()?;
        if fields.next().is_some() {
            return None;
        }
        self.terms
            .extend(Row::new(names, aliases, tags).into_terms());
        for project in &references {
            self.rows
                .entry(project.clone())
                .or_default()
                .push(Row::new(names, aliases, tags));
        }
        for pair in parts(pairs) {
            self.add_pair(pair, &references)?;
        }
        Some(())
    }

    fn add_pair(&mut self, value: &str, references: &BTreeSet<ProjectRef>) -> Option<()> {
        let (modern, rest) = value.split_once(':')?;
        let (forge, confidence) = rest.split_once(':')?;
        let modern = ProjectRef::parse(&format!("modrinth:{modern}"))?;
        let forge = ProjectRef::parse(&format!("curseforge:{forge}"))?;
        if !matches!(confidence, "curated" | "verified")
            || !references.contains(&modern)
            || !references.contains(&forge)
        {
            return None;
        }
        self.counterparts
            .entry(modern.clone())
            .or_default()
            .insert(forge.clone());
        self.counterparts.entry(forge).or_default().insert(modern);
        Some(())
    }

    /// Bilingual names for a provider project.
    pub fn names(&self, project: &ProjectRef) -> Option<Names<'data>> {
        self.rows.get(project)?.first().map(|row| row.names)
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

impl<'data> Row<'data> {
    fn new(names: Names<'data>, aliases: &str, tags: &str) -> Self {
        Self {
            names,
            zh: names.zh.map_or_else(String::new, normalize),
            en: names.en.map_or_else(String::new, normalize),
            aliases: aliases
                .split(['/', '|', ',', '，'])
                .map(normalize)
                .filter(|alias| !alias.is_empty())
                .collect(),
            tags: parts(tags).map(normalize).collect(),
        }
    }

    fn into_terms(self) -> impl Iterator<Item = String> {
        [self.zh, self.en]
            .into_iter()
            .chain(self.aliases)
            .chain(self.tags)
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
    rows: &'a [Row<'_>],
) -> Option<Hit<'a>> {
    rows.iter()
        .filter_map(|row| {
            Some(Hit {
                project,
                names: row.names,
                tier: row
                    .matching_tier(query)
                    .or_else(|| mixed_tier(row, segments))?,
            })
        })
        .min_by_key(|hit| hit.tier)
}

fn mixed_tier(row: &Row<'_>, segments: &[String]) -> Option<Tier> {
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

fn named(field: &str) -> Option<&str> {
    (!field.is_empty()).then_some(field)
}
fn parts(field: &str) -> impl Iterator<Item = &str> {
    field.split('|').filter(|value| !value.is_empty())
}
fn normalize(value: &str) -> String {
    value
        .nfkc()
        .flat_map(char::to_lowercase)
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/content/content_names/src/lib.rs"]
mod tests;
