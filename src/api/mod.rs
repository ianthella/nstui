//! NationStates API areas. Each area lives in its own submodule behind a clear boundary.

pub mod internal;
pub mod official;
pub mod unofficial;

pub use official::query::{shard_url, RegionName, Scope, ShardList};
