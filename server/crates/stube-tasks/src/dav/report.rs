//! The two reports that phones read a list with: named tasks, or all of them.

use std::collections::HashMap;

use axum::response::{IntoResponse, Response};
use http::StatusCode as Status;
use stube_dav::{
    Multistatus, Response as Entry,
    caldav::{self, Refused},
};

use super::{Folder, ICAL, task_error};
use crate::store::Store;

/// How much text one answer holds.
const MAX_ANSWER: usize = 8 << 20;

pub(super) async fn report(
    store: &mut Store,
    folder: &Folder,
    body: &[u8],
) -> Result<Response, Status> {
    let unsupported = || Ok(task_error(Refused::FILTER));
    let asked = match caldav::parse_report(body, "VTODO") {
        Ok(asked) => asked,
        Err(Refused::Filter) => return unsupported(),
        Err(Refused::Unreadable) => return Err(Status::BAD_REQUEST),
    };
    if asked.range.is_some() {
        return unsupported();
    }
    let all = asked.paths.is_none();
    let wanted = if let Some(paths) = asked.paths {
        let name = |path: &String| folder.name(path).map(str::to_owned);
        let names: Option<Vec<_>> = paths.iter().map(name).collect();
        names.ok_or(Status::BAD_REQUEST)?
    } else {
        let listed = store.listing(folder).await?;
        listed.into_iter().map(|(href, _)| href).collect()
    };
    let include = asked.mode.asks(&caldav::data_name());
    let room = if include { MAX_ANSWER } else { 0 };
    let files = store.files(folder, &wanted, room).await?;
    let files: HashMap<_, _> = files
        .iter()
        .map(|file| (file.href.as_str(), file))
        .collect();
    let mut result = Multistatus::new();
    for name in wanted {
        let path = format!("{}{name}", folder.path);
        let Some(file) = files.get(name.as_str()) else {
            result.push(Entry::status(path, Status::NOT_FOUND));
            continue;
        };
        let mut props = stube_dav::file(&file.tag(), ICAL);
        if include {
            let Some(text) = &file.text else {
                // A phone asks again for the names that did not fit. A query names none, so
                // it is refused instead of answered in part.
                if all {
                    return Err(Status::INSUFFICIENT_STORAGE);
                }
                result.push(Entry::status(path, Status::INSUFFICIENT_STORAGE));
                continue;
            };
            props.push(caldav::data(text));
        }
        result.push(Entry::selected(&path, props, &asked.mode));
    }
    Ok(result.answer().into_response())
}
