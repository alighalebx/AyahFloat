pub mod db;
pub mod matcher;
pub mod normalizer;

pub use db::{AyahEntry, QuranDb};
pub use matcher::{AyahMatch, RecitationMode, RecitationStateMachine};
pub use normalizer::normalize_arabic;
