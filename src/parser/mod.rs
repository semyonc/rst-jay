//! Parse table construction and conflict resolution.
//!
//! This module builds the parse tables from the LALR(1) automaton
//! and handles shift/reduce and reduce/reduce conflicts.

pub mod conflict;
pub mod table;

// Re-export commonly used types
pub use conflict::{Conflict, ConflictKind, ConflictResolution, ConflictSummary};
pub use table::{build_parse_table, Action, ActionCode, ParseTable, ParseTableBuilder};
