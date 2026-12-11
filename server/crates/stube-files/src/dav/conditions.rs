//! DAV preconditions evaluated in the transaction that changes the affected resources.

use std::collections::{BTreeMap, BTreeSet};

use http::{HeaderMap, Uri};
use stube_dav::{IfHeader, IfList, IfTerm};
use stube_sdk::{CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem};
use uuid::Uuid;

use super::{layout, locks, propfind};
use crate::nodes;

#[derive(Default)]
pub(crate) struct DavIf {
    resources: BTreeMap<Vec<String>, Vec<IfList>>,
}

pub(crate) type Submitted = BTreeMap<Uuid, BTreeSet<Uuid>>;

impl DavIf {
    pub(super) fn parse(uri: &Uri, headers: &HeaderMap, target: &[String]) -> Result<Self, ()> {
        let Some(value) = headers.get("if") else {
            return Ok(Self::default());
        };
        let mut resources = BTreeMap::new();
        match stube_dav::parse_if(value.to_str().map_err(|_| ())?).map_err(|_| ())? {
            IfHeader::Untagged(lists) => {
                resources.insert(target.to_vec(), lists);
            }
            IfHeader::Tagged(tags) => {
                for tag in tags {
                    let tagged: Uri = tag.resource.parse().map_err(|_| ())?;
                    if tagged.query().is_some() || !tagged.path().starts_with("/dav/files/") {
                        return Err(());
                    }
                    if tagged.authority().is_some() {
                        let authority = uri
                            .authority()
                            .map(http::uri::Authority::as_str)
                            .or_else(|| headers.get("host")?.to_str().ok())
                            .ok_or(())?;
                        let origin: Uri =
                            format!("{}://{authority}", uri.scheme_str().unwrap_or("http"))
                                .parse()
                                .map_err(|_| ())?;
                        stube_dav::parse_destination(&tag.resource, &origin).map_err(|_| ())?;
                    }
                    let path = super::segments(tagged.path()).ok_or(())?;
                    resources.entry(path).or_default().extend(tag.lists);
                }
            }
        }
        Ok(Self { resources })
    }

    pub(crate) async fn evaluate(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
    ) -> Result<Submitted, Problem> {
        let mut submitted = Submitted::new();
        for (path, lists) in &self.resources {
            let resource = layout::resolve(ctx, tx, principal, path, false).await?;
            let node = resource.as_ref().and_then(|r| r.node.as_ref());
            let id = node.map(|n| nodes::node_id(&n.id)).transpose()?;
            let (token, etag) = if let Some(id) = id {
                locks::lock_node(tx, id).await?;
                let current = layout::resolve(ctx, tx, principal, path, false).await?;
                let current = current.as_ref().and_then(|r| r.node.as_ref());
                if current.map(|n| nodes::node_id(&n.id)).transpose()? != Some(id) {
                    return Err(Problem::core(CoreProblem::PreconditionFailed));
                }
                (
                    locks::active_lock(tx, id).await?.map(|(token, _)| token),
                    current.map(propfind::etag),
                )
            } else {
                (None, None)
            };
            let mut matched = false;
            for list in lists {
                if list.0.iter().all(|c| {
                    let equal = match &c.term {
                        IfTerm::StateToken(value) => {
                            token.is_some_and(|t| locks::parse_token(value) == Some(t))
                        }
                        IfTerm::EntityTag(value) => {
                            etag.as_deref() == Some(value.trim_start_matches("W/"))
                        }
                    };
                    equal != c.negated
                }) {
                    matched = true;
                    if let Some(id) = id {
                        submitted
                            .entry(id)
                            .or_default()
                            .extend(list.0.iter().filter_map(|c| {
                                if let IfTerm::StateToken(value) = &c.term
                                    && !c.negated
                                {
                                    locks::parse_token(value)
                                } else {
                                    None
                                }
                            }));
                    }
                }
            }
            if !matched {
                return Err(Problem::core(CoreProblem::PreconditionFailed));
            }
        }
        Ok(submitted)
    }
}
