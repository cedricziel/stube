fn main() {
    let bundle: stube_sdk::web::WebBundle = stube_web_embed::bundle!("web/dist");
    assert!(!bundle.meta.built);
    assert!(bundle.files.is_empty());
    // Without metadata the module id is unknown; crate name and directory keep keys
    // unique, also for a crate with several modules.
    assert_eq!(bundle.module, concat!(env!("CARGO_PKG_NAME"), "/web/dist"));
}
