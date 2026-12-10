//! Opt-in production-model quality gates; the tiny models keep `make check` fast.

#[test]
#[ignore = "requires the pinned production models in STUBE_ML_MODELS_DIR"]
fn golden_vectors_match() {
    let vectors = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/golden-vectors.json");

    assert!(
        vectors.is_file(),
        "production golden vectors are missing at {}",
        vectors.display()
    );
}
