//! LR automaton construction and LALR lookahead computation.
//!
//! This module provides the LR(0) automaton construction algorithm,
//! LALR(1) lookahead computation, and related types for representing
//! states and transitions.

pub mod lalr;
pub mod lr0;
pub mod state;

// Re-export commonly used types
pub use lalr::{compute_lalr, GotoId, GotoMap, LalrBuilder, LalrResult, Lookaheads};
pub use lr0::{build_lr0, Lr0Builder};
pub use state::{format_item, Automaton, Item, Reductions, Shifts, State, StateId};
