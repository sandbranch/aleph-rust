//! Formulas: Aleph's language for them (`packages/shared/src/formula`), held to
//! its answers on the corpus LibreOffice checks it with (`tests/formulas.rs`).

pub mod eval;
pub mod functions;
pub mod parse;
mod texts;
pub mod value;
pub(crate) mod world;

pub use value::{Fail, Value};
pub(crate) use world::Computed;
pub use world::{begins, read_value, spans, stored};
