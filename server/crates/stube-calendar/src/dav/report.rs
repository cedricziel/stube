//! Whole-event multiget and unfiltered weekly collection queries.
use super::{CAL, COLLECTION, Response, Status, Store, entry, properties, resource, xml};
use futures_util::TryStreamExt as _;
use quick_xml::{
    NsReader,
    events::Event,
    name::{Namespace, ResolveResult},
};
use stube_dav::{DAV, Multistatus, PropFindMode, PropName, Property, Response as Entry};

#[derive(PartialEq, Eq)]
enum Node {
    Query,
    Multi,
    Props,
    Field,
    Href,
    Filter,
    Calendar,
    Event,
}

fn parse(body: &[u8]) -> Option<(PropFindMode, Option<Vec<String>>)> {
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().expand_empty_elements = true;
    let mut stack = Vec::new();
    let mut started = false;
    let mut filter = false;
    let mut calendar = false;
    let mut event = false;
    let mut prop = false;
    let mut names = Vec::new();
    let mut paths = Vec::new();
    let mut href = String::new();
    loop {
        let (ns, e) = reader.read_resolved_event().ok()?;
        match e {
            Event::Start(el) => {
                let ResolveResult::Bound(Namespace(uri)) = ns else {
                    return None;
                };
                let local = el.local_name();
                let name = local.as_ref();
                let node = match (stack.last(), uri, name) {
                    (None, CAL, "calendar-query") if !started => Node::Query,
                    (None, CAL, "calendar-multiget") if !started => Node::Multi,
                    (Some(Node::Query | Node::Multi), DAV, "prop") if !prop => {
                        prop = true;
                        Node::Props
                    }
                    (Some(Node::Props), _, _)
                        if names.len() < 16 && name.len() + uri.len() <= 256 =>
                    {
                        names.push(PropName::new(uri, name));
                        Node::Field
                    }
                    (Some(Node::Multi), DAV, "href") if paths.len() < 64 => Node::Href,
                    (Some(Node::Query), CAL, "filter") if !filter => {
                        filter = true;
                        Node::Filter
                    }
                    (Some(Node::Filter), CAL, "comp-filter") if !calendar => {
                        calendar = true;
                        Node::Calendar
                    }
                    (Some(Node::Calendar), CAL, "comp-filter") if !event => {
                        event = true;
                        Node::Event
                    }
                    _ => return None,
                };
                if matches!(node, Node::Calendar | Node::Event) {
                    let expected = if node == Node::Calendar {
                        "VCALENDAR"
                    } else {
                        "VEVENT"
                    };
                    if el.try_get_attribute("name").ok()??.value.as_ref() != expected {
                        return None;
                    }
                }
                started = true;
                stack.push(node);
            }
            Event::End(_) => {
                if stack.pop()? == Node::Href {
                    paths.push(resource(&href)?.to_owned());
                    href.clear();
                }
            }
            Event::Text(s) if stack.last() == Some(&Node::Href) => {
                href.push_str(&s.xml10_content());
            }
            Event::Text(s) if s.xml10_content().trim().is_empty() => {}
            Event::Decl(_) if !started => {}
            Event::Comment(_) => {}
            Event::Eof
                if stack.is_empty() && !names.is_empty() && (calendar || !paths.is_empty()) =>
            {
                return Some((PropFindMode::Prop(names), (!calendar).then_some(paths)));
            }
            _ => return None,
        }
    }
}

pub(super) async fn report(store: &mut Store, body: &[u8]) -> Result<Response, Status> {
    let (mode, requested) = parse(body).ok_or(Status::BAD_REQUEST)?;
    let data = PropName::new(CAL, "calendar-data");
    let include = matches!(&mode,PropFindMode::Prop(names) if names.contains(&data));
    // One snapshot for the whole report. Omit payloads on ETag-only refreshes.
    let mut rows = sqlx::query_as::<_, (String, Option<uuid::Uuid>, Option<String>)>(
        "WITH selected AS (
          SELECT href FROM events WHERE household_id=$1 AND $2::text[] IS NULL
          UNION ALL SELECT unnest($2::text[])
        )
        SELECT s.href,e.etag,CASE WHEN $3 THEN e.payload END FROM selected s
        LEFT JOIN events e ON e.household_id=$1 AND e.href=s.href
        ORDER BY s.href LIMIT 2001",
    )
    .bind(store.tx.household().uuid())
    .bind(requested)
    .bind(include)
    .fetch(store.tx.conn());
    let mut result = Multistatus::new();
    let mut remaining = 8_usize << 20;
    while let Some((href, tag, source)) = rows
        .try_next()
        .await
        .map_err(|_| Status::INTERNAL_SERVER_ERROR)?
    {
        if result.responses().len() >= 2000 {
            return Err(Status::INSUFFICIENT_STORAGE);
        }
        let path = format!("{COLLECTION}{href}");
        if let Some(tag) = tag {
            let mut props = properties(tag);
            if let Some(source) = source {
                remaining = remaining
                    .checked_sub(source.len())
                    .ok_or(Status::INSUFFICIENT_STORAGE)?;
                // XML normalizes physical CRLF. Keep CR as a character reference.
                let mut field = Property::text(data.clone(), source);
                field.value = field.value.map(|s| s.replace('\r', "&#13;"));
                props.push(field);
            }
            result.push(entry(&path, props, &mode));
        } else {
            result.push(Entry::status(path, Status::NOT_FOUND));
        }
    }
    Ok(xml(&result))
}
