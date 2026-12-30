//! The ML worker's contract (photo-intelligence design D1 and D3): the model catalog and
//! its pinned lock file, the wire types of every worker route, and the client the photos
//! module uses.

pub mod catalog;
pub mod client;
#[cfg(feature = "testing")]
pub mod testing;
pub mod wire;
