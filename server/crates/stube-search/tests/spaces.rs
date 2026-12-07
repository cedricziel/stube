//! The per-space HNSW indexes (task 3.3): one per declared space, created idempotently in
//! an instance transaction, and refused when an index of another dimension exists.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::Arc;

use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::contributions::{self, Validators};
use stube_sdk::scope::TxScope;
use stube_sdk::search::{
    DocumentPage, DocumentSource, EmbeddingSpace, QueryEmbedder, SearchSource,
};
use stube_sdk::{
    BoxFuture, Capability, Contributions, Manifest, Module, ModuleError, ModulesConfig, Problem,
    Registry, SearchError,
};
use stube_search::spaces::{QueryEmbedderValidator, Spaces, SpacesError, ensure_indexes};

/// A source whose documents no test reindexes.
struct NoDocuments;

impl DocumentSource for NoDocuments {
    fn page<'a>(
        &'a self,
        _scope: &'a TxScope,
        _cursor: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
        Box::pin(async { Ok(DocumentPage::new(Vec::new(), None)) })
    }
}

/// An embedder that fails when used; the spaces tests only declare it.
struct UnusedEmbedder(EmbeddingSpace);

impl QueryEmbedder for UnusedEmbedder {
    fn space(&self) -> EmbeddingSpace {
        self.0.clone()
    }

    fn embed_query<'a>(&'a self, _text: &'a str) -> BoxFuture<'a, Result<Vec<f32>, SearchError>> {
        Box::pin(async { Err(SearchError::Storage("not used".into())) })
    }
}

/// A module that declares a search source and, optionally, a query embedder.
struct Declaring {
    spaces: Vec<EmbeddingSpace>,
    embedder: Option<EmbeddingSpace>,
}

impl Module for Declaring {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Search])
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        let mut source = SearchSource::new("notes/note", Arc::new(NoDocuments));
        for space in &self.spaces {
            source = source.space(space.clone());
        }
        c.add(source);
        if let Some(space) = &self.embedder {
            c.add::<Box<dyn QueryEmbedder>>(Box::new(UnusedEmbedder(space.clone())));
        }
        Ok(())
    }
}

/// The spaces `declaring` contributes, as startup derives them.
fn declare(declaring: Declaring) -> Spaces {
    let mut registry = Registry::default();
    registry.register(Box::new(declaring)).unwrap();
    registry.provide(Capability::Search);
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    validators
        .register::<Box<dyn QueryEmbedder>>(Box::new(QueryEmbedderValidator))
        .unwrap();
    let collected = contributions::collect(&order, &validators).unwrap();
    Spaces::from_contributions(&collected.contributions).unwrap()
}

async fn migrated() -> TestDb {
    let test_db = TestDb::with_max_connections(2).await.unwrap();
    migrate(
        test_db.db(),
        &[stube_db::core_migrations(), stube_search::migrations()],
    )
    .await
    .unwrap();
    test_db
}

#[tokio::test]
async fn creates_hnsw_index_per_space() {
    let test_db = migrated().await;
    let spaces = declare(Declaring {
        spaces: vec![
            EmbeddingSpace::new("clip-vit-b32", 4, 0.3),
            EmbeddingSpace::new("text-embedding-3-small", 8, 0.2),
        ],
        embedder: Some(EmbeddingSpace::new("text-embedding-3-small", 8, 0.2)),
    });

    ensure_indexes(test_db.db(), &spaces).await.unwrap();
    // A second start changes nothing.
    ensure_indexes(test_db.db(), &spaces).await.unwrap();

    let indexes: Vec<(String, String)> = sqlx::query_as(
        "SELECT indexname, indexdef FROM pg_indexes \
         WHERE schemaname = 'core' AND indexname LIKE 'search_embeddings_hnsw_%' ORDER BY 1",
    )
    .fetch_all(test_db.db().pool())
    .await
    .unwrap();
    let names: Vec<&str> = indexes.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "search_embeddings_hnsw_clip_vit_b32",
            "search_embeddings_hnsw_text_embedding_3_small"
        ]
    );
    let definition = &indexes[0].1;
    assert!(definition.contains("USING hnsw"), "{definition}");
    assert!(definition.contains("vector(4)"), "{definition}");
    assert!(
        definition.contains("space = 'clip-vit-b32'"),
        "{definition}"
    );
}

#[tokio::test]
async fn index_of_another_dimension_refuses_startup() {
    let test_db = migrated().await;
    let narrow = declare(Declaring {
        spaces: vec![EmbeddingSpace::new("clip-vit-b32", 4, 0.3)],
        embedder: None,
    });
    ensure_indexes(test_db.db(), &narrow).await.unwrap();

    let wider = declare(Declaring {
        spaces: vec![EmbeddingSpace::new("clip-vit-b32", 8, 0.3)],
        embedder: None,
    });
    let error = ensure_indexes(test_db.db(), &wider).await.unwrap_err();

    assert!(
        matches!(
            error,
            SpacesError::IndexDimension {
                index: 4,
                declared: 8,
                ..
            }
        ),
        "{error}"
    );
}
