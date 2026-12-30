//! The two reports that phones read a list with: named tasks, or all of them.

use std::collections::HashMap;

use axum::response::Response;
use http::StatusCode as Status;
use quick_xml::{
    NsReader,
    events::Event,
    name::{Namespace, ResolveResult},
};
use stube_dav::{DAV, Multistatus, PropFindMode, PropName, Property, Response as Entry};

use super::{CAL, Folder, entry, file_name, properties, task_error, task_of, xml};
use crate::store::Store;

const MAX_PATHS: usize = 200;
/// How much text one answer holds.
const MAX_ANSWER: usize = 8 << 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Node {
    Query,
    Multi,
    Props,
    Field,
    Href,
    Filter,
    Calendar,
    Task,
}

enum Refused {
    Unreadable,
    /// RFC 4791, section 7.8: say so instead of answering another question.
    Filter,
}

struct Asked {
    mode: PropFindMode,
    /// The names in a multiget. `None` for a query, which means every task.
    names: Option<Vec<String>>,
}

/// Reads a report that asks for tasks and sets no other condition.
fn parse(folder: &Folder, body: &[u8]) -> Result<Asked, Refused> {
    use Refused::{Filter, Unreadable};
    let mut reader = NsReader::from_reader(body);
    reader.config_mut().expand_empty_elements = true;
    let mut stack: Vec<Node> = Vec::new();
    let (mut started, mut prop, mut filter) = (false, false, None);
    let (mut fields, mut names, mut href) = (Vec::new(), Vec::new(), String::new());
    loop {
        let (namespace, event) = reader.read_resolved_event().map_err(|_| Unreadable)?;
        match event {
            Event::Start(element) => {
                let ResolveResult::Bound(Namespace(uri)) = namespace else {
                    return Err(Unreadable);
                };
                let local = element.local_name();
                let name = local.as_ref();
                let component = || {
                    let name = element.try_get_attribute("name").map_err(|_| Unreadable)?;
                    Ok(name.map(|name| name.value.as_ref().to_owned()))
                };
                let node = match (stack.last(), uri, name) {
                    (None, CAL, "calendar-query") if !started => Node::Query,
                    (None, CAL, "calendar-multiget") if !started => Node::Multi,
                    (Some(Node::Query | Node::Multi), DAV, "prop") if !prop => {
                        prop = true;
                        Node::Props
                    }
                    (Some(Node::Props), _, _)
                        if fields.len() < 16 && name.len() + uri.len() <= 256 =>
                    {
                        fields.push(PropName::new(uri, name));
                        Node::Field
                    }
                    (Some(Node::Multi), DAV, "href") if names.len() < MAX_PATHS => Node::Href,
                    (Some(Node::Query), CAL, "filter") if filter.is_none() => {
                        filter = Some(0);
                        Node::Filter
                    }
                    (Some(Node::Filter), CAL, "comp-filter") if filter == Some(0) => {
                        filter = Some(1);
                        (component()?.as_deref() == Some("VCALENDAR"))
                            .then_some(Node::Calendar)
                            .ok_or(Filter)?
                    }
                    (Some(Node::Calendar), CAL, "comp-filter") if filter == Some(1) => {
                        filter = Some(2);
                        (component()?.as_deref() == Some("VTODO"))
                            .then_some(Node::Task)
                            .ok_or(Filter)?
                    }
                    (Some(Node::Filter | Node::Calendar | Node::Task), _, _) => {
                        return Err(Filter);
                    }
                    _ => return Err(Unreadable),
                };
                started = true;
                stack.push(node);
            }
            Event::End(_) => {
                if stack.pop().ok_or(Unreadable)? == Node::Href {
                    names.push(folder.name(&href).ok_or(Unreadable)?.to_owned());
                    href.clear();
                }
            }
            Event::Text(text) if stack.last() == Some(&Node::Href) => {
                href.push_str(&text.xml10_content());
            }
            Event::Text(text) if text.xml10_content().trim().is_empty() => {}
            Event::Decl(_) if !started => {}
            Event::Comment(_) => {}
            Event::Eof if stack.is_empty() && !fields.is_empty() => {
                let query = filter.is_some_and(|depth| depth > 0);
                if !query && names.is_empty() {
                    return Err(Unreadable);
                }
                return Ok(Asked {
                    mode: PropFindMode::Prop(fields),
                    names: (!query).then_some(names),
                });
            }
            _ => return Err(Unreadable),
        }
    }
}

pub(super) async fn report(
    store: &mut Store,
    folder: &Folder,
    body: &[u8],
) -> Result<Response, Status> {
    let asked = match parse(folder, body) {
        Ok(asked) => asked,
        Err(Refused::Filter) => return Ok(task_error("<C:supported-filter/>")),
        Err(Refused::Unreadable) => return Err(Status::BAD_REQUEST),
    };
    let all = asked.names.is_none();
    let wanted = if let Some(names) = asked.names {
        names
    } else {
        let listed = store.listing(folder).await?;
        listed.into_iter().map(|(id, _)| file_name(id)).collect()
    };
    let data = PropName::new(CAL, "calendar-data");
    let include = matches!(&asked.mode, PropFindMode::Prop(names) if names.contains(&data));
    let tasks: Vec<_> = wanted.iter().filter_map(|name| task_of(name)).collect();
    let files = store.files(folder, &tasks).await?;
    let files: HashMap<_, _> = files.into_iter().map(|file| (file.id, file)).collect();
    let mut remaining = MAX_ANSWER;
    let mut result = Multistatus::new();
    for name in wanted {
        let path = format!("{}{name}", folder.path);
        let Some(file) = task_of(&name).and_then(|id| files.get(&id)) else {
            result.push(Entry::status(path, Status::NOT_FOUND));
            continue;
        };
        let mut props = properties(&file.tag);
        if include {
            let Some(left) = remaining.checked_sub(file.text.len()) else {
                // A phone asks again for the names that did not fit. A query names none, so
                // it is refused instead of answered in part.
                if all {
                    return Err(Status::INSUFFICIENT_STORAGE);
                }
                result.push(Entry::status(path, Status::INSUFFICIENT_STORAGE));
                continue;
            };
            remaining = left;
            // XML normalizes physical CRLF. Keep CR as a character reference.
            let mut field = Property::text(data.clone(), file.text.as_str());
            field.value = field.value.map(|text| text.replace('\r', "&#13;"));
            props.push(field);
        }
        result.push(entry(&path, props, &asked.mode));
    }
    Ok(xml(&result))
}
