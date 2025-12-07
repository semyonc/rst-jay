//! rst-jay: An LALR(1) parser generator for C#.
//!
//! This is a Rust port of jay, originally derived from Berkeley Yacc.
//! It reads grammar specifications in yacc format and generates C# parser code.
//!
//! # Architecture
//!
//! The parser generator follows the classic LALR construction algorithm:
//!
//! 1. **Reader**: Parse the grammar file, build symbol table and rule list
//! 2. **LR(0)**: Construct the LR(0) automaton (states and transitions)
//! 3. **LALR**: Compute LALR(1) lookahead sets
//! 4. **Parser**: Build parse tables, resolve conflicts
//! 5. **Output**: Generate code using skeleton file
//!
//! # Example
//!
//! ```ignore
//! use rst_jay::{Grammar, ParserGenerator};
//!
//! let grammar = Grammar::from_file("parser.y")?;
//! let generator = ParserGenerator::new(grammar);
//! generator.generate(&mut output, skeleton)?;
//! ```

pub mod bitset;
pub mod error;
pub mod grammar;
pub mod lr;
pub mod output;
pub mod parser;

// Re-export commonly used types
pub use bitset::{BitMatrix, BitSet};
pub use error::{Diagnostics, JayError, Location, Result, SourceSnippet, Warning};
pub use grammar::{
    parse_file, parse_string, Associativity, FirstSets, Grammar, GrammarAnalysis, GrammarExt, Rule,
    RuleId, Symbol, SymbolClass, SymbolId, SymbolTable,
};
pub use lr::{
    build_lr0, compute_lalr, Automaton, GotoId, GotoMap, Item, LalrBuilder, LalrResult, Lookaheads,
    Lr0Builder, Reductions, Shifts, State, StateId,
};
pub use output::{CodeGenerator, OutputWriter, SkeletonLine, SkeletonProcessor, VerboseWriter};
pub use parser::{
    build_parse_table, Action, ActionCode, Conflict, ConflictKind, ConflictResolution,
    ConflictSummary, ParseTable, ParseTableBuilder,
};

/// Version string for the parser generator.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default skeleton directory (can be overridden).
pub const DEFAULT_SKEL_DIRECTORY: &str = "/usr/share/jay";

/// Configuration options for the parser generator.
#[derive(Debug, Clone)]
pub struct Config {
    /// Generate C# output (use #line directives).
    pub csharp: bool,

    /// Include debugging code in generated parser.
    pub debug: bool,

    /// Generate verbose output file (y.output).
    pub verbose: bool,

    /// File prefix for output files (default: "y").
    pub file_prefix: String,

    /// Skeleton directory path.
    pub skel_directory: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            csharp: false,
            debug: false,
            verbose: false,
            file_prefix: "y".to_string(),
            skel_directory: DEFAULT_SKEL_DIRECTORY.to_string(),
        }
    }
}

impl Config {
    /// Create a new configuration with C# output enabled.
    pub fn csharp() -> Self {
        Self {
            csharp: true,
            ..Default::default()
        }
    }

    /// Enable debug code generation.
    pub fn with_debug(mut self) -> Self {
        self.debug = true;
        self
    }

    /// Enable verbose output.
    pub fn with_verbose(mut self) -> Self {
        self.verbose = true;
        self
    }

    /// Set the file prefix.
    pub fn with_file_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.file_prefix = prefix.into();
        self
    }

    /// Set the skeleton directory.
    pub fn with_skel_directory(mut self, dir: impl Into<String>) -> Self {
        self.skel_directory = dir.into();
        self
    }

    /// Get the line format string for source mapping.
    pub fn line_format(&self) -> &'static str {
        if self.csharp {
            "#line {line} \"{file}\"\n"
        } else {
            "\t\t\t\t\t// line {line} \"{file}\"\n"
        }
    }

    /// Get the default line format (when file is not specified).
    pub fn default_line_format(&self) -> &'static str {
        if self.csharp {
            "#line default\n"
        } else {
            "\t\t\t\t\t// line {line}\n"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_default() {
        let config = Config::default();
        assert!(!config.csharp);
        assert!(!config.debug);
        assert!(!config.verbose);
        assert_eq!(config.file_prefix, "y");
    }

    #[test]
    fn test_config_builder() {
        let config = Config::csharp()
            .with_debug()
            .with_verbose()
            .with_file_prefix("parser");

        assert!(config.csharp);
        assert!(config.debug);
        assert!(config.verbose);
        assert_eq!(config.file_prefix, "parser");
    }
}
