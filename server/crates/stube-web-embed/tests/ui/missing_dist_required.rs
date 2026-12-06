const BUNDLE: stube_sdk::web::WebBundle = stube_web_embed::bundle!("web/dist");

fn main() {
    let _ = BUNDLE;
}
