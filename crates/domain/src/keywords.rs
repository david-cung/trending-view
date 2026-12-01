//! Keyword normalization and expansion.

use serde::{Deserialize, Serialize};

use crate::campaign::{CampaignConfig, KeywordStrategy};
use crate::niche::NicheDefinition;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeywordSource {
    Manual,
    Niche,
    Combination,
}

impl KeywordSource {
    pub fn as_str(self) -> &'static str {
        match self {
            KeywordSource::Manual => "manual",
            KeywordSource::Niche => "niche",
            KeywordSource::Combination => "combination",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpandedKeyword {
    pub keyword: String,
    pub source: KeywordSource,
}

/// Lowercases, trims and collapses internal whitespace. Unicode-aware lowercase
/// so that Vietnamese and other non-ASCII keywords normalize consistently.
pub fn normalize(keyword: &str) -> String {
    let mut out = String::with_capacity(keyword.len());
    for word in keyword.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(word.chars().flat_map(char::to_lowercase));
    }
    out
}

/// Modifiers used for the `Combinations` strategy, per language.
fn modifiers(language: Option<&str>) -> &'static [&'static str] {
    match language {
        Some("vi") => &["hướng dẫn", "review", "mới nhất", "cho người mới"],
        Some("es") => &["tutorial", "explicado", "mejores", "historia"],
        Some("pt") => &["tutorial", "explicado", "melhores", "história"],
        _ => &["explained", "for beginners", "best", "story"],
    }
}

/// Builds the ordered, de-duplicated keyword list for a campaign.
///
/// Order: manual seeds, then niche dictionary keywords matching the campaign
/// language/region, then combinations. Truncated to `config.max_keywords`.
pub fn expand(config: &CampaignConfig, niche: Option<&NicheDefinition>) -> Vec<ExpandedKeyword> {
    let limit = config.max_keywords as usize;
    let mut out: Vec<ExpandedKeyword> = Vec::new();
    let push = |kw: &str, source: KeywordSource, out: &mut Vec<ExpandedKeyword>| {
        let norm = normalize(kw);
        if norm.is_empty() || out.len() >= limit || out.iter().any(|e| e.keyword == norm) {
            return;
        }
        out.push(ExpandedKeyword {
            keyword: norm,
            source,
        });
    };

    for seed in &config.seed_keywords {
        push(seed, KeywordSource::Manual, &mut out);
    }

    if config.keyword_strategy != KeywordStrategy::Manual {
        if let Some(niche) = niche {
            let lang = config.language.as_deref();
            let region = config.region_code.as_deref();
            // Region-specific first, then language-specific, then generic.
            let ranked = niche
                .keywords
                .iter()
                .filter(|k| k.country.is_some() && k.country.as_deref() == region)
                .chain(niche.keywords.iter().filter(|k| {
                    k.country.is_none() && k.language.is_some() && k.language.as_deref() == lang
                }))
                .chain(
                    niche
                        .keywords
                        .iter()
                        .filter(|k| k.country.is_none() && k.language.is_none()),
                );
            for k in ranked {
                push(&k.keyword, KeywordSource::Niche, &mut out);
            }
            // Without dictionary entries for the campaign language, fall back to English.
            let has_lang =
                lang.is_some() && niche.keywords.iter().any(|k| k.language.as_deref() == lang);
            if !has_lang {
                for k in niche
                    .keywords
                    .iter()
                    .filter(|k| k.country.is_none() && k.language.as_deref() == Some("en"))
                {
                    push(&k.keyword, KeywordSource::Niche, &mut out);
                }
            }
        }
    }

    if config.keyword_strategy == KeywordStrategy::Combinations {
        let bases: Vec<String> = out.iter().map(|e| e.keyword.clone()).collect();
        for base in &bases {
            for m in modifiers(config.language.as_deref()) {
                push(&format!("{base} {m}"), KeywordSource::Combination, &mut out);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::niche::builtin_niches;

    #[test]
    fn normalizes_unicode() {
        assert_eq!(normalize("  Lịch   SỬ  Việt "), "lịch sử việt");
        assert_eq!(normalize("\tAI\nTools "), "ai tools");
    }

    #[test]
    fn expands_with_dictionary_and_limit() {
        let niches = builtin_niches();
        let gaming = niches.iter().find(|n| n.slug == "gaming").unwrap();
        let cfg = CampaignConfig {
            seed_keywords: vec!["speedrun".into()],
            language: Some("vi".into()),
            max_keywords: 5,
            ..Default::default()
        };
        let kws = expand(&cfg, Some(gaming));
        assert_eq!(kws.len(), 5);
        assert_eq!(kws[0].keyword, "speedrun");
        assert_eq!(kws[0].source, KeywordSource::Manual);
        assert!(kws.iter().skip(1).all(|k| k.source == KeywordSource::Niche));
        // Vietnamese keywords are ranked before generic ones.
        assert!(kws[1..].iter().any(|k| !k.keyword.is_ascii()));
    }

    #[test]
    fn manual_strategy_ignores_niche() {
        let niches = builtin_niches();
        let cfg = CampaignConfig {
            seed_keywords: vec!["a".into(), "A".into()],
            keyword_strategy: KeywordStrategy::Manual,
            ..Default::default()
        };
        let kws = expand(&cfg, niches.first());
        assert_eq!(kws.len(), 1);
    }

    #[test]
    fn combinations() {
        let cfg = CampaignConfig {
            seed_keywords: vec!["chess".into()],
            keyword_strategy: KeywordStrategy::Combinations,
            max_keywords: 10,
            ..Default::default()
        };
        let kws = expand(&cfg, None);
        assert_eq!(kws.len(), 5);
        assert!(kws.iter().any(|k| k.keyword == "chess explained"));
    }
}
