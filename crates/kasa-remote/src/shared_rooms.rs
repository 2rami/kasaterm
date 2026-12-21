//! Account-to-account rooms: the gateway's store for published conversations and immutable fork material.
//! The app and phone clients were removed on 2026-12-21; the gateway keeps serving until its stored data is settled.

pub mod store;
