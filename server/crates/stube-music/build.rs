//! Rebuild the embedded library when its web bundle changes.

fn main() {
    stube_web_embed::track("web/dist");
}
