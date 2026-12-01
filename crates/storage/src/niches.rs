use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use ynh_domain::time::now_ts;
use ynh_domain::{builtin_niches, NicheDefinition, NicheKeyword};

use crate::{Result, StorageError};

#[derive(Debug, Clone, Serialize)]
pub struct NicheRow {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub name_vi: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub parent_slug: Option<String>,
    pub is_custom: bool,
    pub keyword_count: i64,
    /// Channels assigned to this niche (not including child niches).
    pub channel_count: i64,
}

/// Inserts built-in niches that do not yet exist. User edits are preserved.
pub fn seed_builtin(conn: &Connection) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for (order, n) in builtin_niches().iter().enumerate() {
        upsert_definition(&tx, n, order as i64, false)?;
    }
    tx.commit()?;
    Ok(())
}

fn upsert_definition(
    conn: &Connection,
    n: &NicheDefinition,
    order: i64,
    overwrite: bool,
) -> Result<i64> {
    let parent_id: Option<i64> = match &n.parent_slug {
        Some(p) => conn
            .query_row("SELECT id FROM niches WHERE slug = ?1", [p], |r| r.get(0))
            .optional()?,
        None => None,
    };
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM niches WHERE slug = ?1", [&n.slug], |r| {
            r.get(0)
        })
        .optional()?;
    let id = match existing {
        Some(id) if overwrite => {
            conn.execute(
                "UPDATE niches SET name=?2, name_vi=?3, description=?4, icon=?5, color=?6, parent_id=?7
                 WHERE id=?1",
                params![id, n.name, n.name_vi, n.description, n.icon, n.color, parent_id],
            )?;
            id
        }
        Some(id) => return Ok(id),
        None => {
            conn.execute(
                "INSERT INTO niches (slug, name, name_vi, description, icon, color, parent_id, is_custom, sort_order, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![n.slug, n.name, n.name_vi, n.description, n.icon, n.color, parent_id, n.is_custom, order, now_ts()],
            )?;
            conn.last_insert_rowid()
        }
    };
    let mut stmt = conn.prepare_cached(
        "INSERT OR IGNORE INTO niche_keywords (niche_id, keyword, language, country) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for k in &n.keywords {
        stmt.execute(params![
            id,
            ynh_domain::keywords::normalize(&k.keyword),
            k.language.clone().unwrap_or_default(),
            k.country.clone().unwrap_or_default()
        ])?;
    }
    Ok(id)
}

pub fn list(conn: &Connection) -> Result<Vec<NicheRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT n.id, n.slug, n.name, n.name_vi, n.description, n.icon, n.color, p.slug, n.is_custom,
                (SELECT COUNT(*) FROM niche_keywords k WHERE k.niche_id = n.id),
                COALESCE((SELECT rc.n FROM row_counts rc WHERE rc.name = 'niche:' || n.id), 0)
         FROM niches n LEFT JOIN niches p ON p.id = n.parent_id
         ORDER BY n.sort_order, n.name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(NicheRow {
            id: r.get(0)?,
            slug: r.get(1)?,
            name: r.get(2)?,
            name_vi: r.get(3)?,
            description: r.get(4)?,
            icon: r.get(5)?,
            color: r.get(6)?,
            parent_slug: r.get(7)?,
            is_custom: r.get(8)?,
            keyword_count: r.get(9)?,
            channel_count: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn niche_id(conn: &Connection, slug: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row("SELECT id FROM niches WHERE slug = ?1", [slug], |r| {
            r.get(0)
        })
        .optional()?)
}

pub fn get_definition(conn: &Connection, slug: &str) -> Result<Option<NicheDefinition>> {
    let row = conn
        .query_row(
            "SELECT n.id, n.slug, n.name, n.name_vi, n.description, n.icon, n.color, p.slug, n.is_custom
             FROM niches n LEFT JOIN niches p ON p.id = n.parent_id WHERE n.slug = ?1",
            [slug],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    NicheDefinition {
                        slug: r.get(1)?,
                        name: r.get(2)?,
                        name_vi: r.get(3)?,
                        description: r.get(4)?,
                        icon: r.get(5)?,
                        color: r.get(6)?,
                        parent_slug: r.get(7)?,
                        keywords: vec![],
                        is_custom: r.get(8)?,
                    },
                ))
            },
        )
        .optional()?;
    let Some((id, mut def)) = row else {
        return Ok(None);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT keyword, language, country FROM niche_keywords WHERE niche_id = ?1 ORDER BY id",
    )?;
    def.keywords = stmt
        .query_map([id], |r| {
            let lang: String = r.get(1)?;
            let country: String = r.get(2)?;
            Ok(NicheKeyword {
                keyword: r.get(0)?,
                language: (!lang.is_empty()).then_some(lang),
                country: (!country.is_empty()).then_some(country),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(def))
}

pub fn all_definitions(conn: &Connection) -> Result<Vec<NicheDefinition>> {
    let slugs: Vec<String> = conn
        .prepare("SELECT slug FROM niches ORDER BY sort_order, name")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::with_capacity(slugs.len());
    for s in slugs {
        if let Some(d) = get_definition(conn, &s)? {
            out.push(d);
        }
    }
    Ok(out)
}

/// Creates or replaces a niche definition (custom or imported). Built-in niches
/// may receive additional keywords but keep their identity.
pub fn save_definition(conn: &Connection, def: &NicheDefinition) -> Result<i64> {
    def.validate()
        .map_err(|e| StorageError::Invalid(e.to_string()))?;
    if let Some(parent) = &def.parent_slug {
        if niche_id(conn, parent)?.is_none() {
            return Err(StorageError::Invalid(format!(
                "unknown parent niche {parent}"
            )));
        }
    }
    let existing_custom: Option<bool> = conn
        .query_row(
            "SELECT is_custom FROM niches WHERE slug=?1",
            [&def.slug],
            |r| r.get(0),
        )
        .optional()?;
    let order: i64 = conn.query_row(
        "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM niches",
        [],
        |r| r.get(0),
    )?;
    let mut d = def.clone();
    d.is_custom = existing_custom.unwrap_or(true);
    let id = upsert_definition(conn, &d, order, true)?;
    Ok(id)
}

/// Imports a bundle. Parents are resolved after all niches exist, so order in
/// the bundle does not matter.
pub fn import(conn: &Connection, defs: &[NicheDefinition]) -> Result<usize> {
    if defs.len() > 1000 {
        return Err(StorageError::Invalid(
            "too many niches in bundle (max 1000)".into(),
        ));
    }
    for d in defs {
        d.validate()
            .map_err(|e| StorageError::Invalid(e.to_string()))?;
    }
    for d in defs {
        let mut without_parent = d.clone();
        without_parent.parent_slug = None;
        if niche_id(conn, &d.slug)?.is_none() {
            save_definition(conn, &without_parent)?;
        }
    }
    for d in defs {
        save_definition(conn, d)?;
    }
    Ok(defs.len())
}

pub fn delete_custom(conn: &Connection, slug: &str) -> Result<()> {
    let n = conn.execute(
        "DELETE FROM niches WHERE slug = ?1 AND is_custom = 1",
        [slug],
    )?;
    if n == 0 {
        return Err(StorageError::Invalid(
            "only custom niches can be deleted".into(),
        ));
    }
    Ok(())
}

pub fn assign_channel(
    conn: &Connection,
    channel_id: i64,
    niche_id: i64,
    source: &str,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR IGNORE INTO channel_niches (channel_id, niche_id, source, assigned_at) VALUES (?1, ?2, ?3, ?4)",
    )?
    .execute(params![channel_id, niche_id, source, now_ts()])?;
    Ok(())
}
