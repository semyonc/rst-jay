//! Grammar representation and parsing.
//!
//! This module provides types and functions for:
//! - Representing grammar symbols (terminals and non-terminals)
//! - Representing production rules
//! - Parsing yacc/bison grammar files
//! - Grammar analysis for LR construction

pub mod analysis;
pub mod reader;
pub mod rule;
pub mod symbol;

// Re-export commonly used types
pub use analysis::{FirstSets, GrammarAnalysis};
pub use reader::{parse_file, parse_string, Lexer, Parser, Token};
pub use rule::{Grammar, GrammarExt, Rule, RuleBuilder, RuleId};
pub use symbol::{Associativity, Symbol, SymbolClass, SymbolId, SymbolTable};
