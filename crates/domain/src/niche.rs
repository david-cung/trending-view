use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NicheKeyword {
    pub keyword: String,
    /// ISO 639-1 language, `None` = any language.
    #[serde(default)]
    pub language: Option<String>,
    /// ISO 3166-1 region, `None` = any region.
    #[serde(default)]
    pub country: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NicheDefinition {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub name_vi: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Lucide icon name.
    #[serde(default)]
    pub icon: Option<String>,
    /// Hex color, e.g. `#22d3ee`.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub parent_slug: Option<String>,
    #[serde(default)]
    pub keywords: Vec<NicheKeyword>,
    #[serde(default)]
    pub is_custom: bool,
}

/// Versioned JSON envelope for niche import/export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NicheBundle {
    pub format: String,
    pub version: u32,
    pub niches: Vec<NicheDefinition>,
}

impl NicheBundle {
    pub const FORMAT: &'static str = "youtube-niche-harvester/niches";
    pub const VERSION: u32 = 1;

    pub fn new(niches: Vec<NicheDefinition>) -> Self {
        NicheBundle {
            format: Self::FORMAT.to_string(),
            version: Self::VERSION,
            niches,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum NicheError {
    #[error("invalid niche: {0}")]
    Invalid(String),
}

impl NicheDefinition {
    pub fn validate(&self) -> Result<(), NicheError> {
        let err = |m: &str| Err(NicheError::Invalid(format!("{}: {m}", self.slug)));
        if self.slug.is_empty()
            || self.slug.len() > 64
            || !self
                .slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return err("slug must be 1-64 chars of a-z, 0-9 or '-'");
        }
        if self.name.trim().is_empty() || self.name.len() > 80 {
            return err("name must be 1-80 characters");
        }
        if let Some(color) = &self.color {
            let ok = color.len() == 7
                && color.starts_with('#')
                && color[1..].bytes().all(|b| b.is_ascii_hexdigit());
            if !ok {
                return err("color must be #rrggbb");
            }
        }
        if let Some(icon) = &self.icon {
            if icon.len() > 48 || !icon.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return err("invalid icon name");
            }
        }
        if self.parent_slug.as_deref() == Some(self.slug.as_str()) {
            return err("a niche cannot be its own parent");
        }
        if self.keywords.len() > 500 {
            return err("too many keywords (max 500)");
        }
        for k in &self.keywords {
            if k.keyword.trim().is_empty() || k.keyword.chars().count() > 120 {
                return err("keywords must be 1-120 characters");
            }
        }
        if self.description.as_ref().is_some_and(|d| d.len() > 2000) {
            return err("description too long");
        }
        Ok(())
    }
}

fn kw<'a>(list: &'a [&'a str], language: &str) -> impl Iterator<Item = NicheKeyword> + 'a {
    let language = language.to_string();
    list.iter().map(move |k| NicheKeyword {
        keyword: (*k).to_string(),
        language: Some(language.clone()),
        country: None,
    })
}

#[allow(clippy::too_many_arguments)]
fn niche(
    slug: &str,
    name: &str,
    name_vi: &str,
    icon: &str,
    color: &str,
    parent: Option<&str>,
    en: &[&str],
    vi: &[&str],
) -> NicheDefinition {
    NicheDefinition {
        slug: slug.into(),
        name: name.into(),
        name_vi: Some(name_vi.into()),
        description: None,
        icon: Some(icon.into()),
        color: Some(color.into()),
        parent_slug: parent.map(Into::into),
        keywords: kw(en, "en").chain(kw(vi, "vi")).collect(),
        is_custom: false,
    }
}

/// Built-in taxonomy. Seed keywords are starting points for discovery, not an
/// exhaustive description of each niche.
pub fn builtin_niches() -> Vec<NicheDefinition> {
    let mut v = vec![
        niche(
            "business",
            "Business",
            "Kinh doanh",
            "briefcase",
            "#38bdf8",
            None,
            &[
                "small business ideas",
                "entrepreneur story",
                "startup advice",
                "side hustle",
                "business case study",
            ],
            &[
                "ý tưởng kinh doanh",
                "khởi nghiệp",
                "kinh doanh online",
                "bài học kinh doanh",
            ],
        ),
        niche(
            "finance",
            "Finance",
            "Tài chính",
            "landmark",
            "#22c55e",
            None,
            &[
                "personal finance",
                "investing for beginners",
                "stock market explained",
                "passive income",
                "budgeting tips",
            ],
            &[
                "tài chính cá nhân",
                "đầu tư chứng khoán",
                "quản lý tiền",
                "thu nhập thụ động",
            ],
        ),
        niche(
            "technology",
            "Technology",
            "Công nghệ",
            "cpu",
            "#06b6d4",
            None,
            &[
                "tech review",
                "gadget unboxing",
                "smartphone comparison",
                "pc build",
                "tech news",
            ],
            &[
                "đánh giá công nghệ",
                "mở hộp điện thoại",
                "tin công nghệ",
                "lắp ráp pc",
            ],
        ),
        niche(
            "artificial-intelligence",
            "Artificial Intelligence",
            "Trí tuệ nhân tạo",
            "brain-circuit",
            "#a855f7",
            Some("technology"),
            &[
                "artificial intelligence explained",
                "machine learning tutorial",
                "ai news",
                "large language models",
            ],
            &["trí tuệ nhân tạo", "học máy", "tin tức ai"],
        ),
        niche(
            "ai-tools",
            "AI Tools",
            "Công cụ AI",
            "sparkles",
            "#c084fc",
            Some("artificial-intelligence"),
            &[
                "ai tools",
                "chatgpt tutorial",
                "ai video generator",
                "ai productivity tools",
                "best ai apps",
            ],
            &[
                "công cụ ai",
                "hướng dẫn chatgpt",
                "tạo video bằng ai",
                "ứng dụng ai",
            ],
        ),
        niche(
            "gaming",
            "Gaming",
            "Trò chơi",
            "gamepad-2",
            "#ef4444",
            None,
            &[
                "gameplay walkthrough",
                "game review",
                "lets play",
                "indie games",
                "gaming highlights",
            ],
            &[
                "chơi game",
                "đánh giá game",
                "game mobile",
                "hướng dẫn chơi game",
            ],
        ),
        niche(
            "pokemon",
            "Pokemon",
            "Pokemon",
            "circle-dot",
            "#facc15",
            Some("gaming"),
            &[
                "pokemon cards opening",
                "pokemon challenge",
                "pokemon nuzlocke",
                "pokemon go",
                "pokemon tcg",
            ],
            &["mở thẻ pokemon", "pokemon việt nam", "thử thách pokemon"],
        ),
        niche(
            "entertainment",
            "Entertainment",
            "Giải trí",
            "clapperboard",
            "#f472b6",
            None,
            &[
                "funny videos",
                "celebrity news",
                "reaction video",
                "challenge video",
            ],
            &["giải trí", "video hài", "thử thách vui"],
        ),
        niche(
            "movies",
            "Movies",
            "Phim ảnh",
            "film",
            "#fb923c",
            Some("entertainment"),
            &[
                "movie review",
                "film analysis",
                "movie trailer breakdown",
                "best movies",
            ],
            &["review phim", "phân tích phim", "phim hay"],
        ),
        niche(
            "movie-recaps",
            "Movie Recaps",
            "Tóm tắt phim",
            "film",
            "#fdba74",
            Some("movies"),
            &[
                "movie recap",
                "movie explained",
                "film summary",
                "movie ending explained",
            ],
            &["tóm tắt phim", "review phim hay", "tóm tắt phim kinh dị"],
        ),
        niche(
            "storytelling",
            "Storytelling",
            "Kể chuyện",
            "book-open",
            "#eab308",
            None,
            &[
                "storytime",
                "scary stories",
                "reddit stories",
                "true stories narrated",
            ],
            &[
                "kể chuyện",
                "truyện ma",
                "chuyện có thật",
                "truyện đêm khuya",
            ],
        ),
        niche(
            "history",
            "History",
            "Lịch sử",
            "landmark",
            "#d97706",
            None,
            &[
                "history documentary",
                "ancient history",
                "world war 2 history",
                "history explained",
            ],
            &["lịch sử việt nam", "lịch sử thế giới", "chuyện lịch sử"],
        ),
        niche(
            "science",
            "Science",
            "Khoa học",
            "flask-conical",
            "#14b8a6",
            None,
            &[
                "science explained",
                "physics explained",
                "space documentary",
                "science experiments",
            ],
            &["khoa học", "khám phá vũ trụ", "thí nghiệm khoa học"],
        ),
        niche(
            "mystery",
            "Mystery",
            "Bí ẩn",
            "search",
            "#8b5cf6",
            None,
            &[
                "unsolved mysteries",
                "mystery explained",
                "strange phenomena",
                "lost civilizations",
            ],
            &["bí ẩn", "điều bí ẩn chưa giải mã", "bí ẩn thế giới"],
        ),
        niche(
            "true-crime",
            "True Crime",
            "Vụ án có thật",
            "shield-alert",
            "#dc2626",
            Some("mystery"),
            &[
                "true crime documentary",
                "cold case",
                "criminal case explained",
                "true crime stories",
            ],
            &["vụ án có thật", "kỳ án", "hồ sơ vụ án"],
        ),
        niche(
            "education",
            "Education",
            "Giáo dục",
            "graduation-cap",
            "#3b82f6",
            None,
            &[
                "study tips",
                "online course",
                "learn english",
                "math explained",
            ],
            &["học tiếng anh", "mẹo học tập", "giáo dục"],
        ),
        niche(
            "psychology",
            "Psychology",
            "Tâm lý học",
            "brain",
            "#ec4899",
            None,
            &[
                "psychology facts",
                "dark psychology",
                "self improvement psychology",
                "mental health",
            ],
            &["tâm lý học", "sự thật tâm lý", "sức khỏe tinh thần"],
        ),
        niche(
            "philosophy",
            "Philosophy",
            "Triết học",
            "scroll",
            "#94a3b8",
            None,
            &[
                "philosophy explained",
                "stoicism",
                "existentialism",
                "philosophers",
            ],
            &["triết học", "chủ nghĩa khắc kỷ", "triết lý sống"],
        ),
        niche(
            "health",
            "Health",
            "Sức khỏe",
            "heart-pulse",
            "#f43f5e",
            None,
            &[
                "health tips",
                "nutrition science",
                "sleep science",
                "healthy habits",
            ],
            &["sức khỏe", "dinh dưỡng", "mẹo sống khỏe"],
        ),
        niche(
            "fitness",
            "Fitness",
            "Thể hình",
            "dumbbell",
            "#10b981",
            Some("health"),
            &[
                "home workout",
                "gym routine",
                "calisthenics",
                "weight loss workout",
            ],
            &["tập gym", "tập thể dục tại nhà", "giảm cân"],
        ),
        niche(
            "travel",
            "Travel",
            "Du lịch",
            "plane",
            "#0ea5e9",
            None,
            &[
                "travel vlog",
                "travel guide",
                "budget travel",
                "things to do in",
            ],
            &["du lịch", "review du lịch", "du lịch bụi"],
        ),
        niche(
            "food",
            "Food",
            "Ẩm thực",
            "utensils",
            "#f59e0b",
            None,
            &["recipe", "street food", "cooking tutorial", "food review"],
            &["nấu ăn", "ẩm thực đường phố", "món ngon", "review đồ ăn"],
        ),
        niche(
            "animals",
            "Animals",
            "Động vật",
            "paw-print",
            "#84cc16",
            None,
            &[
                "funny animals",
                "wildlife documentary",
                "pet care",
                "animal rescue",
            ],
            &["động vật", "thú cưng", "thế giới động vật"],
        ),
        niche(
            "nature",
            "Nature",
            "Thiên nhiên",
            "trees",
            "#22c55e",
            None,
            &[
                "nature documentary",
                "relaxing nature",
                "national parks",
                "earth documentary",
            ],
            &[
                "thiên nhiên",
                "cảnh đẹp thiên nhiên",
                "phim tài liệu thiên nhiên",
            ],
        ),
        niche(
            "animation",
            "Animation",
            "Hoạt hình",
            "palette",
            "#e879f9",
            None,
            &[
                "animation short film",
                "animated story",
                "2d animation",
                "animation process",
            ],
            &["hoạt hình", "phim hoạt hình ngắn", "truyện hoạt hình"],
        ),
        niche(
            "documentary",
            "Documentary",
            "Phim tài liệu",
            "video",
            "#64748b",
            None,
            &[
                "full documentary",
                "documentary film",
                "investigative documentary",
            ],
            &["phim tài liệu", "phóng sự", "tài liệu khám phá"],
        ),
        niche(
            "productivity",
            "Productivity",
            "Năng suất",
            "list-checks",
            "#2dd4bf",
            None,
            &[
                "productivity tips",
                "time management",
                "notion setup",
                "study with me",
            ],
            &["năng suất", "quản lý thời gian", "thói quen tốt"],
        ),
    ];
    // A few region-specific examples; users can add more per niche.
    if let Some(n) = v.iter_mut().find(|n| n.slug == "food") {
        n.keywords.push(NicheKeyword {
            keyword: "ẩm thực sài gòn".into(),
            language: Some("vi".into()),
            country: Some("VN".into()),
        });
        n.keywords.push(NicheKeyword {
            keyword: "bbq texas".into(),
            language: Some("en".into()),
            country: Some("US".into()),
        });
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_are_valid_and_parents_exist() {
        let all = builtin_niches();
        assert_eq!(all.len(), 27);
        for n in &all {
            n.validate().unwrap();
            if let Some(p) = &n.parent_slug {
                assert!(all.iter().any(|x| &x.slug == p), "missing parent {p}");
            }
        }
        let mut slugs: Vec<_> = all.iter().map(|n| n.slug.as_str()).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), all.len());
    }

    #[test]
    fn bundle_roundtrip() {
        let bundle = NicheBundle::new(builtin_niches());
        let json = serde_json::to_string(&bundle).unwrap();
        let back: NicheBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(back.niches, bundle.niches);
    }

    #[test]
    fn rejects_bad_definitions() {
        let mut n = builtin_niches().remove(0);
        n.slug = "Bad Slug".into();
        assert!(n.validate().is_err());
        let mut n = builtin_niches().remove(0);
        n.color = Some("red".into());
        assert!(n.validate().is_err());
    }
}
