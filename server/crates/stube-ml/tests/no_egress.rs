//! While serving, the worker holds no outbound HTTP client (photo-intelligence spec,
//! "Nothing leaves the process or the server"): the serve path is compiled without
//! `reqwest`, and this test pins that the modules it runs never name it.

#[test]
fn serve_makes_no_outbound_connection() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for file in [
        "src/main.rs",
        "src/http.rs",
        "src/state.rs",
        "src/auth.rs",
        "src/config.rs",
        "src/metrics.rs",
        "src/logging.rs",
    ] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        assert!(
            !source.contains("reqwest"),
            "{file} names an outbound HTTP client in the serve path"
        );
    }
}
