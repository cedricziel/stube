//! The Stube API gateway: one route table for core and module REST routes and module
//! protocol routes, mounted on one router behind one request pipeline (api-gateway
//! design §2, §3).

mod table;

#[cfg(test)]
mod testing;

pub use table::{RouteEntry, RouteKind, RouteTable, register_validators};
