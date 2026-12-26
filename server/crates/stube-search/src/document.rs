//! A submitted [`IndexDocument`] as `core.search_pending.doc` carries it between the
//! caller's transaction and the drain (search-and-activity D3.1).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use stube_sdk::search::IndexDocument;
use stube_sdk::time::OffsetDateTime;

/// The document the drain applies, as JSON in `core.search_pending.doc`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredDocument {
    pub(crate) title: String,
    pub(crate) body: String,
    pub(crate) language: Option<String>,
    /// Facet key to its values, as `core.search_documents.facets` stores it.
    pub(crate) facets: BTreeMap<String, Vec<String>>,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) updated_at: OffsetDateTime,
    pub(crate) embeddings: Vec<StoredEmbedding>,
}

/// `text` without the NUL characters that neither PostgreSQL `text` nor `jsonb` can
/// store. A document whose title or body carried one was never indexed, not even by
/// its name; dropping them keeps the rest searchable, and a UTF-16 file read as UTF-8
/// (a NUL after every letter) turns back into its words.
pub(crate) fn storable(text: &str) -> String {
    text.replace('\0', "")
}

impl From<&IndexDocument> for StoredDocument {
    fn from(doc: &IndexDocument) -> Self {
        let mut facets: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for facet in &doc.facets {
            facets
                .entry(facet.key.clone())
                .or_default()
                .extend(facet.values.iter().map(|value| storable(value)));
        }
        Self {
            title: storable(&doc.title),
            body: storable(&doc.body),
            language: doc.language.clone(),
            facets,
            created_at: doc.created_at,
            updated_at: doc.updated_at,
            embeddings: doc
                .embeddings
                .iter()
                .map(|embedding| StoredEmbedding {
                    space: embedding.space.clone(),
                    vector: embedding.vector.clone(),
                })
                .collect(),
        }
    }
}

/// One embedding of a stored document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct StoredEmbedding {
    pub(crate) space: String,
    pub(crate) vector: Vec<f32>,
}

impl StoredEmbedding {
    /// The vector as pgvector's text input, `[0.1,-0.2,…]`.
    pub(crate) fn literal(&self) -> String {
        let mut literal = String::with_capacity(self.vector.len() * 10 + 2);
        literal.push('[');
        for (index, component) in self.vector.iter().enumerate() {
            if index > 0 {
                literal.push(',');
            }
            literal.push_str(&component.to_string());
        }
        literal.push(']');
        literal
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stube_sdk::{Embedding, Facet, GlobalId};
    use uuid::Uuid;

    fn document() -> IndexDocument {
        let id = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let at = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        IndexDocument::new(id, 3, "Title", "Body", at, at)
            .language(Some("de-DE"))
            .facet(Facet::new("year", ["2025", "2026"]))
            .embedding(Embedding::new("clip-vit-b32", vec![0.5, -1.0]))
    }

    #[test]
    fn keeps_every_field_of_a_document() {
        let stored = StoredDocument::from(&document());

        assert_eq!(stored.title, "Title");
        assert_eq!(stored.body, "Body");
        assert_eq!(stored.language.as_deref(), Some("de-DE"));
        assert_eq!(stored.facets["year"], ["2025", "2026"]);
        assert_eq!(stored.embeddings[0].space, "clip-vit-b32");
        assert_eq!(stored.embeddings[0].literal(), "[0.5,-1]");
    }

    #[test]
    fn serialises_and_reads_back() {
        let stored = StoredDocument::from(&document());
        let json = serde_json::to_value(&stored).unwrap();
        assert_eq!(
            serde_json::from_value::<StoredDocument>(json).unwrap(),
            stored
        );
    }

    #[test]
    fn a_nul_character_never_reaches_a_stored_field() {
        let mut doc = document();
        doc.title = "Mie\0tvertrag.txt".to_owned();
        doc.body = "M\0i\0e\0t\0e \0Kaution".to_owned();
        doc.facets = vec![Facet::new("name", ["a\0b"])];

        let stored = StoredDocument::from(&doc);

        assert_eq!(stored.title, "Mietvertrag.txt");
        assert_eq!(stored.body, "Miete Kaution");
        assert_eq!(stored.facets["name"], ["ab"]);
        let json = serde_json::to_string(&stored).unwrap();
        assert!(!json.contains("\\u0000"), "{json}");
    }
}
