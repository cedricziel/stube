//! The worker logs sizes, counts, durations and error codes only (photo-intelligence
//! spec, "Nothing leaves the process or the server"): request content never reaches a
//! log line.

/// Fields that carry request content and must never be logged.
pub const CONTENT_FIELDS: [&str; 6] = [
    "text",
    "texts",
    "image",
    "images",
    "embedding",
    "embeddings",
];

/// Whether `field` may appear in a log line.
#[must_use]
pub fn loggable_field(field: &str) -> bool {
    !CONTENT_FIELDS.contains(&field)
}

/// A summary of one embedding request: the model and how many items, never the items.
#[must_use]
pub fn request_summary(endpoint: &str, model: &str, items: usize) -> String {
    format!("{endpoint} model={model} items={items}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_text_never_logged() {
        let summary = request_summary("text-embeddings", "clip-xlmr-b32@1", 2);

        assert!(!summary.contains("Anna"));
        assert!(!summary.contains("Geburtstag"));
        for field in CONTENT_FIELDS {
            assert!(!loggable_field(field), "{field}");
        }
        assert!(loggable_field("model"));
        assert!(loggable_field("duration_ms"));
    }
}
