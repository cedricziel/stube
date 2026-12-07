//! Embedding spaces: the spaces the compiled-in modules and query embedders declare,
//! checked once at startup, and the HNSW index each space gets on `core.search_embeddings`
//! (search-and-activity D2, D4).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use stube_db::Db;
use stube_sdk::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator,
};
use stube_sdk::search::{EmbeddingSpace, QueryEmbedder, SearchSource};

/// The most components pgvector builds an HNSW index over.
const MAX_DIMENSION: u32 = 2_000;

/// A space name: `[a-z][a-z0-9-]*`, at most 48 bytes, as `core.search_embeddings` checks.
fn is_space_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    name.len() <= 48
        && first.is_ascii_lowercase()
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Why the declared spaces cannot be used; startup stops.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SpacesError {
    /// A space name is not a plain space name.
    #[error("embedding space `{name}` must match `[a-z][a-z0-9-]*` and be at most 48 bytes")]
    InvalidName {
        /// The declared name.
        name: String,
    },
    /// A dimension is zero or beyond what HNSW indexes.
    #[error(
        "embedding space `{name}` declares dimension {dimension}; it must be 1 to {MAX_DIMENSION}"
    )]
    InvalidDimension {
        /// The declared name.
        name: String,
        /// The declared dimension.
        dimension: u32,
    },
    /// A maximum distance is negative or not finite.
    #[error(
        "embedding space `{name}` declares max_distance {max_distance}; it must be finite and at least 0"
    )]
    InvalidDistance {
        /// The declared name.
        name: String,
        /// The declared distance.
        max_distance: f32,
    },
    /// One name is declared with two dimensions.
    #[error("embedding space `{name}` is declared with dimension {first} and again with {second}")]
    DimensionConflict {
        /// The declared name.
        name: String,
        /// The dimension declared first.
        first: u32,
        /// The dimension declared again.
        second: u32,
    },
    /// The HNSW index of a space was built for another dimension.
    #[error(
        "the HNSW index of embedding space `{name}` was built with dimension {index}, the space \
         declares {declared}; drop the index and restart"
    )]
    IndexDimension {
        /// The space's name.
        name: String,
        /// The dimension in `pg_indexes`.
        index: u32,
        /// The declared dimension.
        declared: u32,
    },
    /// The database failed.
    #[error(transparent)]
    Db(#[from] stube_db::DbError),
}

impl From<sqlx::Error> for SpacesError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(stube_db::DbError::Sqlx(error))
    }
}

/// The embedding spaces declared by every enabled module and query embedder, by name.
#[derive(Debug, Clone, Default)]
pub struct Spaces {
    /// The spaces, by name.
    spaces: BTreeMap<String, EmbeddingSpace>,
}

impl Spaces {
    /// The spaces the contributions of `all` declare: those of every [`SearchSource`] and
    /// every [`QueryEmbedder`].
    ///
    /// # Errors
    ///
    /// [`SpacesError`] for an invalid declaration, or one name declared with two
    /// dimensions.
    pub fn from_contributions(all: &AllContributions) -> Result<Self, SpacesError> {
        let mut declared: Vec<EmbeddingSpace> = all
            .get::<SearchSource>()
            .flat_map(|(_, source)| source.spaces.iter().cloned())
            .collect();
        declared.extend(
            all.get::<Box<dyn QueryEmbedder>>()
                .map(|(_, embedder)| embedder.space()),
        );
        Self::from_declared(declared)
    }

    /// The spaces of `declared`, checked and keyed by name.
    ///
    /// A name declared twice must carry the same dimension; the stricter (smaller)
    /// `max_distance` is kept.
    ///
    /// # Errors
    ///
    /// [`SpacesError`] for an invalid declaration, or one name declared with two
    /// dimensions.
    fn from_declared(
        declared: impl IntoIterator<Item = EmbeddingSpace>,
    ) -> Result<Self, SpacesError> {
        let mut spaces = BTreeMap::new();
        for space in declared {
            check_declaration(&space)?;
            match spaces.entry(space.name.clone()) {
                Entry::Vacant(entry) => {
                    entry.insert(space);
                }
                Entry::Occupied(mut entry) => {
                    let existing: &mut EmbeddingSpace = entry.get_mut();
                    if existing.dimension != space.dimension {
                        return Err(SpacesError::DimensionConflict {
                            name: space.name,
                            first: existing.dimension,
                            second: space.dimension,
                        });
                    }
                    existing.max_distance = existing.max_distance.min(space.max_distance);
                }
            }
        }
        Ok(Self { spaces })
    }

    /// The space `name`, if declared.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&EmbeddingSpace> {
        self.spaces.get(name)
    }

    /// Every declared space, by name.
    pub fn iter(&self) -> impl Iterator<Item = &EmbeddingSpace> {
        self.spaces.values()
    }

    /// Whether nothing declared a space.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.spaces.is_empty()
    }
}

fn check_declaration(space: &EmbeddingSpace) -> Result<(), SpacesError> {
    if !is_space_name(&space.name) {
        return Err(SpacesError::InvalidName {
            name: space.name.clone(),
        });
    }
    if space.dimension == 0 || space.dimension > MAX_DIMENSION {
        return Err(SpacesError::InvalidDimension {
            name: space.name.clone(),
            dimension: space.dimension,
        });
    }
    if !space.max_distance.is_finite() || space.max_distance < 0.0 {
        return Err(SpacesError::InvalidDistance {
            name: space.name.clone(),
            max_distance: space.max_distance,
        });
    }
    Ok(())
}

/// Creates the HNSW index of every declared space in an instance transaction; run once
/// at startup. Idempotent.
///
/// # Errors
///
/// [`SpacesError::IndexDimension`] when an index of another dimension exists, or
/// [`SpacesError`] when the database fails.
pub async fn ensure_indexes(db: &Db, spaces: &Spaces) -> Result<(), SpacesError> {
    let mut tx = db.instance_tx().await?;
    for space in spaces.iter() {
        let index = index_name(&space.name);
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT indexdef FROM pg_indexes WHERE schemaname = 'core' AND indexname = $1",
        )
        .bind(&index)
        .fetch_optional(tx.conn())
        .await?;
        match existing {
            Some(definition) => {
                if let Some(index) = index_dimension(&definition)
                    && index != space.dimension
                {
                    return Err(SpacesError::IndexDimension {
                        name: space.name.clone(),
                        index,
                        declared: space.dimension,
                    });
                }
            }
            None => {
                sqlx::raw_sql(sqlx::AssertSqlSafe(index_sql(&index, space)))
                    .execute(tx.conn())
                    .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(())
}

/// The index name of space `name`; spaces cannot repeat a letter through `-` and `_`,
/// which the name grammar forbids, so this is injective.
fn index_name(space: &str) -> String {
    format!("search_embeddings_hnsw_{}", space.replace('-', "_"))
}

fn index_sql(index: &str, space: &EmbeddingSpace) -> String {
    format!(
        "CREATE INDEX IF NOT EXISTS {index} ON core.search_embeddings USING hnsw \
         ((embedding::vector({dimension})) vector_cosine_ops) WHERE space = '{name}'",
        dimension = space.dimension,
        name = space.name,
    )
}

/// The dimension an existing HNSW index was built with, read from its definition.
fn index_dimension(definition: &str) -> Option<u32> {
    let at = definition.find("::vector(")? + "::vector(".len();
    let rest = &definition[at..];
    let end = rest.find(')')?;
    rest[..end].parse().ok()
}

/// Refuses a query embedder whose space could not be indexed.
#[derive(Debug)]
pub struct QueryEmbedderValidator;

impl ContributionValidator for QueryEmbedderValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let errors = all
            .get::<Box<dyn QueryEmbedder>>()
            .filter_map(|(module, embedder)| {
                let space = embedder.space();
                check_declaration(&space)
                    .err()
                    .map(|error| ContributionError {
                        modules: vec![module],
                        kind: <Box<dyn QueryEmbedder> as Contribution>::KIND,
                        item: space.name,
                        reason: error.to_string(),
                    })
            })
            .collect::<Vec<_>>();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_space_name_outside_the_grammar() {
        let space = EmbeddingSpace::new("Clip_Vit", 4, 0.3);
        let error = Spaces::from_declared([space]).unwrap_err();
        assert!(matches!(error, SpacesError::InvalidName { .. }), "{error}");
    }

    #[test]
    fn rejects_a_dimension_hnsw_cannot_index() {
        let error =
            Spaces::from_declared([EmbeddingSpace::new("clip-vit-b32", 2_001, 0.3)]).unwrap_err();
        assert!(
            matches!(error, SpacesError::InvalidDimension { .. }),
            "{error}"
        );
    }

    #[test]
    fn redeclared_dimension_refuses_startup() {
        let error = Spaces::from_declared([
            EmbeddingSpace::new("clip-vit-b32", 512, 0.3),
            EmbeddingSpace::new("clip-vit-b32", 768, 0.3),
        ])
        .unwrap_err();

        assert!(
            matches!(error, SpacesError::DimensionConflict { .. }),
            "{error}"
        );
        let message = error.to_string();
        assert!(
            message.contains("clip-vit-b32") && message.contains("512") && message.contains("768"),
            "{message}"
        );
    }

    #[test]
    fn one_name_keeps_the_stricter_distance() {
        let spaces = Spaces::from_declared([
            EmbeddingSpace::new("clip-vit-b32", 512, 0.4),
            EmbeddingSpace::new("clip-vit-b32", 512, 0.2),
        ])
        .unwrap();

        assert_eq!(spaces.iter().count(), 1);
        assert_eq!(spaces.get("clip-vit-b32").unwrap().max_distance, 0.2);
    }
}
