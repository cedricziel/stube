//! Rebuild when a fixture UI is built.

fn main() {
    stube_web_embed::track("web/alpha/dist");
    stube_web_embed::track("web/beta/dist");
}
