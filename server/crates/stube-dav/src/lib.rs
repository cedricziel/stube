//! `WebDAV` helpers for every module that serves it (files design D1 and D13, RFC 4918): the
//! request documents that `PROPFIND`, `PROPPATCH` and `LOCK` carry, and the `207 Multistatus`
//! and `DAV:error` responses. [`collections`] and [`caldav`] hold what the modules share that
//! show their data to phones. Who may see or change what stays with the module.
//!
//! Every parser is bounded: at most [`MAX_XML_BYTES`] of input and [`MAX_XML_DEPTH`]
//! nested elements, and a document type declaration is refused, so a request can
//! neither expand entities nor exhaust the stack.

pub mod caldav;
pub mod collections;
pub mod headers;
pub mod parse;
pub mod privileges;
pub mod write;

pub use collections::{Asked, asked, ctag_name, file, refusal};
pub use headers::{
    Depth, Destination, HeaderError, IfCondition, IfHeader, IfList, IfTerm, Overwrite,
    TaggedIfList, Timeout, parse_depth, parse_destination, parse_if, parse_overwrite,
    parse_timeout,
};
pub use parse::{
    LockRequest, LockScope, PropFind, PropFindMode, PropName, PropPatch, PropPatchOp,
    PropertyValue, XmlError, parse_lock, parse_propfind, parse_proppatch,
};
pub use privileges::{Write, need_privileges, privileges};
pub use write::{Multistatus, PropStat, Property, Response, error_body, unescape_text};

/// The most request XML one `WebDAV` method accepts.
pub const MAX_XML_BYTES: usize = 1 << 20;

/// The deepest element nesting a request document may use.
pub const MAX_XML_DEPTH: usize = 32;

/// The DAV namespace URI.
pub const DAV: &str = "DAV:";

#[cfg(test)]
mod tests {
    use super::*;
    use quick_xml::NsReader;
    use quick_xml::events::Event;

    fn d(body: &str) -> String {
        format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>{body}")
    }

    #[test]
    fn propfind_parses_allprop_propname_and_prop() {
        let allprop = d("<D:propfind xmlns:D=\"DAV:\"><D:allprop/></D:propfind>");
        assert_eq!(
            parse_propfind(allprop.as_bytes()).unwrap(),
            PropFind {
                mode: PropFindMode::AllProp
            }
        );
        // No body at all is `allprop` (RFC 4918 §9.1).
        assert_eq!(
            parse_propfind(b"").unwrap(),
            PropFind {
                mode: PropFindMode::AllProp
            }
        );
        let propname = d("<D:propfind xmlns:D=\"DAV:\"><D:propname/></D:propfind>");
        assert_eq!(
            parse_propfind(propname.as_bytes()).unwrap(),
            PropFind {
                mode: PropFindMode::PropName
            }
        );
        let prop = d(
            "<D:propfind xmlns:D=\"DAV:\" xmlns:S=\"https://example.test/ns\"><D:prop>\
             <D:displayname/><D:getcontentlength/><S:custom/></D:prop></D:propfind>",
        );
        assert_eq!(
            parse_propfind(prop.as_bytes()).unwrap(),
            PropFind {
                mode: PropFindMode::Prop(vec![
                    PropName::dav("displayname"),
                    PropName::dav("getcontentlength"),
                    PropName::new("https://example.test/ns", "custom"),
                ])
            }
        );
    }

    #[test]
    fn xml_with_trailing_content_is_rejected() {
        let body = d("<D:propfind xmlns:D=\"DAV:\"><D:allprop/></D:propfind><D:propfind/>");
        assert!(parse_propfind(body.as_bytes()).is_err());

        // Whitespace and a comment after the root are fine.
        let body = d("<D:propfind xmlns:D=\"DAV:\"><D:propname/></D:propfind> <!-- done -->\n");
        assert!(parse_propfind(body.as_bytes()).is_ok());
    }

    #[test]
    fn xml_with_doctype_is_rejected() {
        let body = d("<!DOCTYPE propfind [<!ENTITY x \"boom\">]>\
             <D:propfind xmlns:D=\"DAV:\"><D:allprop/></D:propfind>");
        assert_eq!(parse_propfind(body.as_bytes()), Err(XmlError::Doctype));
        let lower = d("<!doctype x><D:propfind xmlns:D=\"DAV:\"/>");
        assert_eq!(parse_propfind(lower.as_bytes()), Err(XmlError::Doctype));
    }

    #[test]
    fn xml_over_1_mib_is_rejected() {
        let mut body = String::from("<D:propfind xmlns:D=\"DAV:\"><D:prop>");
        body.push_str(&"<D:x/>".repeat((MAX_XML_BYTES / 6) + 1));
        body.push_str("</D:prop></D:propfind>");
        assert!(body.len() > MAX_XML_BYTES);
        assert_eq!(parse_propfind(body.as_bytes()), Err(XmlError::Oversized));
    }

    #[test]
    fn xml_deeper_than_32_elements_is_rejected() {
        let mut body = String::from("<D:propfind xmlns:D=\"DAV:\">");
        for _ in 0..MAX_XML_DEPTH {
            body.push_str("<D:prop>");
        }
        body.push_str("</D:prop></D:propfind>");
        let body = d(&body);
        assert_eq!(parse_propfind(body.as_bytes()), Err(XmlError::TooDeep));
    }

    #[test]
    fn a_refused_property_says_why() {
        let refused = PropStat::failed(
            http::StatusCode::FORBIDDEN,
            vec![Property::empty(PropName::dav("displayname"))],
        );
        let mut answer = Multistatus::new();
        let why = "cannot-modify-protected-property";
        answer.push(Response::props("/a/", vec![refused.because(why)]));
        let status = "<D:status>HTTP/1.1 403 Forbidden</D:status>";
        let error = format!("<D:error><D:{why}/></D:error></D:propstat>");
        assert!(answer.render().contains(&format!("{status}{error}")));
    }

    #[test]
    fn proppatch_parses_set_and_remove() {
        let body = d("<D:propertyupdate xmlns:D=\"DAV:\"><D:set><D:prop>\
             <Z:author xmlns:Z=\"https://example.test/ns\">Ada &amp; Grace</Z:author>\
             <D:displayname>Notes</D:displayname></D:prop></D:set>\
             <D:remove><D:prop><Z:old xmlns:Z=\"https://example.test/ns\"/></D:prop></D:remove>\
             </D:propertyupdate>");
        let patch = parse_proppatch(body.as_bytes()).unwrap();
        assert_eq!(
            patch.ops,
            vec![
                PropPatchOp::Set {
                    name: PropName::new("https://example.test/ns", "author"),
                    value: PropertyValue("Ada & Grace".into()),
                },
                PropPatchOp::Set {
                    name: PropName::dav("displayname"),
                    value: PropertyValue("Notes".into()),
                },
                PropPatchOp::Remove {
                    name: PropName::new("https://example.test/ns", "old"),
                },
            ]
        );
    }

    #[test]
    fn lock_parses_scope_and_owner() {
        let body = d(
            "<D:lockinfo xmlns:D=\"DAV:\"><D:lockscope><D:exclusive/></D:lockscope>\
             <D:owner><D:href>mailto:ada@example.test</D:href></D:owner></D:lockinfo>",
        );
        assert_eq!(
            parse_lock(body.as_bytes()).unwrap(),
            LockRequest {
                scope: LockScope::Exclusive,
                owner: Some(
                    r#"<D:owner xmlns:D="DAV:"><D:href>mailto:ada@example.test</D:href></D:owner>"#
                        .into()
                ),
            }
        );
        let shared =
            d("<D:lockinfo xmlns:D=\"DAV:\"><D:lockscope><D:shared/></D:lockscope></D:lockinfo>");
        assert_eq!(
            parse_lock(shared.as_bytes()).unwrap(),
            LockRequest {
                scope: LockScope::Shared,
                owner: None,
            }
        );
    }

    #[test]
    fn multistatus_escapes_hrefs_and_names() {
        let mut body = Multistatus::new();
        body.push(Response::props(
            "/dav/files/home/A & B <x>/",
            vec![PropStat::ok(vec![
                Property::text(PropName::dav("displayname"), "A & B <x>"),
                Property::empty(PropName::dav("resourcetype")),
                Property::text(PropName::new("https://example.test/ns", "tag"), "a\"b"),
            ])],
        ));
        let rendered = body.render();

        assert!(rendered.contains("/dav/files/home/A &amp; B &lt;x&gt;/"));
        assert!(rendered.contains("<D:displayname>A &amp; B &lt;x&gt;</D:displayname>"));
        assert!(rendered.contains("<D:resourcetype/>"));
        assert!(rendered.contains("xmlns:x=\"https://example.test/ns\""));
        assert!(rendered.contains("a&quot;b"));
        // The document is well-formed and keeps the DAV namespace.
        let mut reader = NsReader::from_str(&rendered);
        let mut multistatus = false;
        loop {
            let (ns, event) = reader.read_resolved_event().unwrap();
            match event {
                Event::Start(element) | Event::Empty(element) => {
                    if element.local_name().as_ref() == "multistatus" {
                        multistatus = true;
                    }
                }
                Event::Eof => break,
                _ => {}
            }
            let _ = ns;
        }
        assert!(multistatus);
    }

    #[test]
    fn error_body_contains_precondition_element() {
        let body = error_body("propfind-finite-depth").unwrap();
        assert!(body.contains("<D:error xmlns:D=\"DAV:\">"));
        assert!(body.contains("<D:propfind-finite-depth/>"));
        assert!(error_body("has space").is_none());
        assert!(error_body("").is_none());
    }

    #[test]
    fn depth_rejects_unknown_values() {
        assert_eq!(parse_depth(Some("0")), Ok(Depth::Zero));
        assert_eq!(parse_depth(Some("1")), Ok(Depth::One));
        assert_eq!(parse_depth(Some("infinity")), Ok(Depth::Infinity));
        assert!(parse_depth(Some("2")).is_err());
    }

    #[test]
    fn destination_rejects_other_host() {
        let request_origin = http::Uri::from_static("https://files.example.test");
        assert_eq!(
            parse_destination(
                "https://evil.example.test/dav/files/home/photo.jpg",
                &request_origin,
            ),
            Err(HeaderError::ForeignHost)
        );
    }

    #[test]
    fn destination_accepts_same_host_files_path() {
        let request_origin = http::Uri::from_static("https://files.example.test");
        let destination = parse_destination(
            "https://files.example.test/dav/files/home/photo.jpg",
            &request_origin,
        )
        .unwrap();
        assert_eq!(destination.0.path(), "/dav/files/home/photo.jpg");
    }

    #[test]
    fn destination_accepts_only_valid_equivalent_ports() {
        let origin = http::Uri::from_static("https://[::1]:443");
        for (port, valid) in [
            ("", true),
            (":443", true),
            (":444", false),
            (":65536", false),
        ] {
            let uri = format!("https://[::1]{port}/dav/files/home/");
            assert_eq!(parse_destination(&uri, &origin).is_ok(), valid, "{uri}");
        }
    }

    #[test]
    fn if_header_parses_tagged_and_untagged_lists() {
        let untagged = parse_if("(<urn:uuid:lock-a> [\"v1\"]) (Not <urn:uuid:lock-b>)").unwrap();
        assert_eq!(
            untagged,
            IfHeader::Untagged(vec![
                IfList(vec![
                    IfCondition {
                        negated: false,
                        term: IfTerm::StateToken("urn:uuid:lock-a".into()),
                    },
                    IfCondition {
                        negated: false,
                        term: IfTerm::EntityTag("\"v1\"".into()),
                    },
                ]),
                IfList(vec![IfCondition {
                    negated: true,
                    term: IfTerm::StateToken("urn:uuid:lock-b".into()),
                }]),
            ])
        );

        let tagged = parse_if(
            "<https://files.example.test/dav/files/a> (<urn:uuid:lock-a>) \
             <https://files.example.test/dav/files/b> (Not [\"old\"])",
        )
        .unwrap();
        assert_eq!(
            tagged,
            IfHeader::Tagged(vec![
                TaggedIfList {
                    resource: "https://files.example.test/dav/files/a".into(),
                    lists: vec![IfList(vec![IfCondition {
                        negated: false,
                        term: IfTerm::StateToken("urn:uuid:lock-a".into()),
                    }])],
                },
                TaggedIfList {
                    resource: "https://files.example.test/dav/files/b".into(),
                    lists: vec![IfList(vec![IfCondition {
                        negated: true,
                        term: IfTerm::EntityTag("\"old\"".into()),
                    }])],
                },
            ])
        );
    }

    #[test]
    fn overwrite_and_timeout_parse_protocol_values() {
        assert_eq!(parse_overwrite(None), Ok(Overwrite::Yes));
        assert_eq!(parse_overwrite(Some("F")), Ok(Overwrite::No));
        assert_eq!(parse_overwrite(Some("t")), Ok(Overwrite::Yes));
        assert_eq!(parse_timeout(None).unwrap().as_secs(), 600);
        assert_eq!(parse_timeout(Some("Second-7200")).unwrap().as_secs(), 3600);
        assert_eq!(parse_timeout(Some("Infinite")).unwrap().as_secs(), 3600);
    }
}
