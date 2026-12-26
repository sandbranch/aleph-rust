//! Aleph's workspace with no interface: a folder of Org files read, edited and
//! written back, every line nobody edited kept byte for byte.

pub mod built;
pub mod clip;
pub mod code;
pub mod clippings;
pub mod dates;
pub mod doc;
pub mod capture;
pub mod export;
pub mod fields;
pub mod formula;
pub mod history;
pub mod inline;
pub mod kept;
pub mod line;
pub mod meaning;
pub mod merge;
pub mod org;
pub mod phone;
pub mod places;
pub mod search;
pub mod sentence;
pub mod settings;
pub mod shape;
pub mod snapshot;
pub mod tags;
pub mod tools;
pub mod trails;
pub mod view;
pub mod when;

pub use doc::{Key, Workspace};
