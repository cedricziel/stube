//! Re-embeds the Contacts web UI when its build (`web/dist`, from `make web`) changes.

fn main() {
    stube_web_embed::track("web/dist");
}
