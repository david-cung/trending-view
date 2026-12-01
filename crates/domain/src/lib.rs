//! Core domain types shared by every layer of YouTube Niche Harvester.
//!
//! This crate is intentionally free of I/O. It defines normalized records,
//! campaign configuration and lifecycle rules, persistent job payloads, the
//! niche taxonomy, application settings and keyword expansion.

pub mod campaign;
pub mod job;
pub mod keywords;
pub mod model;
pub mod niche;
pub mod settings;
pub mod time;

pub use campaign::*;
pub use job::*;
pub use model::*;
pub use niche::*;
pub use settings::*;
