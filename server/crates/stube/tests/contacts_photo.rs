//! The picture inside a contact, as a browser shows it.
#![expect(
    clippy::unwrap_used,
    reason = "fixture failures abort the integration test"
)]

#[path = "common/contacts.rs"]
mod household;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use household::{CARDS, PHONE_A, PHONE_B, Phone, callers, demote, enabled};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn photo_is_served_with_safe_headers() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let revision = phone.save("ada.vcf", PHONE_A);
    let (user, _) = callers(&f);
    let path = format!("{CARDS}/ada.vcf/photo");
    let shown = f.rest(&user, "GET", &path, None);
    assert_eq!(shown.status, 200, "{}", shown.text);
    assert!(shown.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(shown.bytes.windows(4).any(|end| end == b"IEND"));
    for (name, value) in [
        ("content-type", "image/png"),
        ("x-content-type-options", "nosniff"),
        ("content-security-policy", "sandbox; default-src 'none'"),
        ("cross-origin-resource-policy", "same-origin"),
        ("cache-control", "private, no-cache"),
        ("etag", &format!("\"{revision}\"")),
    ] {
        assert_eq!(shown.headers[name], value, "{name}");
    }
    let known = [
        ("Authorization".into(), format!("Bearer {user}")),
        ("If-None-Match".into(), format!("\"{revision}\"")),
    ];
    let again = parity::request(&f.addr, "GET", &path, &known, None);
    assert_eq!((again.status, again.bytes.len()), (304, 0));
    // What the card says about its picture does not count.
    let page = PHONE_B.replace(
        "END:VCARD",
        "PHOTO;ENCODING=b;TYPE=PNG:PGh0bWw+PHNjcmlwdD4=\r\nEND:VCARD",
    );
    phone.save("page.vcf", &page);
    phone.save("bo.vcf", &PHONE_B.replace("phone-b", "bo"));
    for name in ["page.vcf", "bo.vcf", "nobody.vcf"] {
        let none = f.rest(&user, "GET", &format!("{CARDS}/{name}/photo"), None);
        assert_eq!(none.status, 404, "{name}");
        assert_eq!(none.problem(), "urn:stube:problem:not-found");
    }
    assert_eq!(phone.card("page.vcf"), page);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn photo_address_is_never_fetched() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let (user, _) = callers(&f);
    let elsewhere = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    let address = format!("http://{}/ada.png", elsewhere.local_addr().unwrap());
    let card = PHONE_B.replace(
        "END:VCARD",
        &format!("PHOTO;VALUE=uri:{address}\r\nEND:VCARD"),
    );
    phone.save("ada.vcf", &card);
    let path = format!("{CARDS}/ada.vcf");
    let shown = f.rest(&user, "GET", &path, None);
    assert_eq!(shown.body["contact"]["has_photo"], false);
    let photo = f.rest(&user, "GET", &format!("{path}/photo"), None);
    assert_eq!(photo.status, 404, "{}", photo.text);
    assert_eq!(f.rest(&user, "GET", CARDS, None).status, 200);
    let asked = elsewhere.accept().unwrap_err();
    assert_eq!(asked.kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(phone.card("ada.vcf"), card);
    f.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn guest_gets_no_photo() {
    let f = enabled().await;
    let phone = Phone::new(&f, f.account).await;
    let revision = phone.save("ada.vcf", PHONE_A);
    let (user, _) = callers(&f);
    let writer = f.token("user", "core:read contacts:write", "/api", f.home);
    let refused = |token: &str| {
        for name in ["ada.vcf", "nobody.vcf"] {
            // A cache that knows the picture gets no confirmation either.
            let headers = [
                ("Authorization".into(), format!("Bearer {token}")),
                ("If-None-Match".into(), format!("\"{revision}\"")),
            ];
            let path = format!("{CARDS}/{name}/photo");
            let answer = parity::request(&f.addr, "GET", &path, &headers, None);
            assert_eq!(answer.status, 403, "{}", answer.text);
            assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
        }
    };
    refused(&writer);
    demote(&f, f.account).await;
    refused(&user);
    f.stop().await;
}
