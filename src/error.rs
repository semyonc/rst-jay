//! Error types for the jay parser generator.
//!
//! This module provides structured error types that replace the C version's
//! fprintf/exit error handling pattern.

use std::fmt;
use std::path::PathBuf;
use thiserror::Error;

/// Source location for error reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// Line number (1-indexed)
    pub line: usize,
    /// Column number (1-indexed)
    pub column: usize,
    /// Source file path
    pub file: PathBuf,
}

impl Location {
    pub fn new(file: impl Into<PathBuf>, line: usize, column: usize) -> Self {
        Self {
            line,
            column,
            file: file.into(),
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file.display(), self.line, self.column)
    }
}

/// Snippet of source code for error context.
#[derive(Debug, Clone)]
pub struct SourceSnippet {
    /// The line of source code
    pub line_content: String,
    /// Position within the line (0-indexed)
    pub position: usize,
}

impl SourceSnippet {
    pub fn new(line_content: impl Into<String>, position: usize) -> Self {
        Self {
            line_content: line_content.into(),
            position,
        }
    }

    /// Format the snippet with a caret pointing to the error position.
    pub fn format(&self) -> String {
        let sanitized: String = self
            .line_content
            .chars()
            .map(|c| {
                if c.is_ascii_graphic() || c == ' ' || c == '\t' {
                    c
                } else {
                    '?'
                }
            })
            .collect();

        let caret_line: String = self
            .line_content
            .chars()
            .take(self.position)
            .map(|c| if c == '\t' { '\t' } else { ' ' })
            .chain(std::iter::once('^'))
            .collect();

        format!("{}\n{}", sanitized.trim_end(), caret_line)
    }
}

/// Main error type for jay.
#[derive(Error, Debug)]
pub enum JayError {
    // === Fatal errors ===
    #[error("fatal: {message}")]
    Fatal { message: String },

    #[error("cannot open \"{path}\"")]
    OpenError { path: PathBuf },

    #[error("line {line} is too long")]
    LineTooLong { line: usize },

    #[error("maximum table size exceeded")]
    TableSizeExceeded,

    #[error("too many states")]
    TooManyStates,

    #[error("too many gotos")]
    TooManyGotos,

    // === Syntax errors ===
    #[error("{location}: unexpected end-of-file")]
    UnexpectedEof { location: Location },

    #[error("{location}: syntax error\n{}", snippet.format())]
    SyntaxError {
        location: Location,
        snippet: SourceSnippet,
    },

    #[error("{location}: unmatched /*\n{}", snippet.format())]
    UnterminatedComment {
        location: Location,
        snippet: SourceSnippet,
    },

    #[error("{location}: unterminated string\n{}", snippet.format())]
    UnterminatedString {
        location: Location,
        snippet: SourceSnippet,
    },

    #[error("{location}: unmatched %{{\n{}", snippet.format())]
    UnterminatedText {
        location: Location,
        snippet: SourceSnippet,
    },

    #[error("{location}: unterminated action\n{}", snippet.format())]
    UnterminatedAction {
        location: Location,
        snippet: SourceSnippet,
    },

    #[error("{location}: illegal tag\n{}", snippet.format())]
    IllegalTag {
        location: Location,
        snippet: SourceSnippet,
    },

    #[error("{location}: illegal character\n{}", snippet.format())]
    IllegalCharacter {
        location: Location,
        snippet: SourceSnippet,
    },

    #[error("{location}: illegal $-name\n{}", snippet.format())]
    IllegalDollarName {
        location: Location,
        snippet: SourceSnippet,
    },

    // === Semantic errors ===
    #[error("{location}: illegal use of reserved symbol {symbol}")]
    UsedReserved { location: Location, symbol: String },

    #[error("{location}: the start symbol {symbol} cannot be declared to be a token")]
    TokenizedStart { location: Location, symbol: String },

    #[error("{location}: the start symbol {symbol} is a token")]
    TerminalStart { location: Location, symbol: String },

    #[error("{location}: a token appears on the lhs of a production")]
    TerminalLhs { location: Location },

    #[error("{location}: no grammar has been specified")]
    NoGrammar { location: Location },

    #[error("the start symbol {symbol} is undefined")]
    UndefinedGoal { symbol: String },

    #[error("{location}: ${index} is untyped")]
    UnknownRhs { location: Location, index: i32 },

    // === I/O errors ===
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl JayError {
    /// Create a fatal error with a message.
    pub fn fatal(message: impl Into<String>) -> Self {
        JayError::Fatal {
            message: message.into(),
        }
    }

    /// Create an open error for a file path.
    pub fn open_error(path: impl Into<PathBuf>) -> Self {
        JayError::OpenError { path: path.into() }
    }

    /// Create a syntax error with location and snippet.
    pub fn syntax_error(location: Location, snippet: SourceSnippet) -> Self {
        JayError::SyntaxError { location, snippet }
    }
}

/// Warning type for non-fatal issues.
#[derive(Debug, Clone)]
pub enum Warning {
    /// The type of a symbol has been redeclared.
    RetypedSymbol { location: Location, symbol: String },

    /// The precedence of a symbol has been redeclared.
    ReprecSymbol { location: Location, symbol: String },

    /// The value of a symbol has been redeclared.
    RevaluedSymbol { location: Location, symbol: String },

    /// The start symbol has been redeclared.
    RestartedSymbol { location: Location },

    /// Conflicting %prec specifiers.
    PrecRedeclared { location: Location },

    /// $n references beyond the end of the current rule.
    DollarWarning { location: Location, index: i32 },

    /// $$ is untyped.
    UntypedLhs { location: Location },

    /// $n is untyped.
    UntypedRhs {
        location: Location,
        index: i32,
        symbol: String,
    },

    /// Default action assigns an undefined value to $$.
    DefaultActionWarning { location: Location },

    /// A symbol is undefined.
    UndefinedSymbol { symbol: String },

    /// A rule is never reduced.
    UnusedRule { rule: String, rule_number: usize },

    /// Shift/reduce conflict.
    ShiftReduceConflict {
        state: usize,
        shift_state: usize,
        reduce_rule: usize,
        symbol: String,
    },

    /// Reduce/reduce conflict.
    ReduceReduceConflict {
        state: usize,
        rule1: usize,
        rule2: usize,
        symbol: String,
    },
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::RetypedSymbol { location, symbol } => {
                write!(
                    f,
                    "{}: warning: the type of {} has been redeclared",
                    location, symbol
                )
            }
            Warning::ReprecSymbol { location, symbol } => {
                write!(
                    f,
                    "{}: warning: the precedence of {} has been redeclared",
                    location, symbol
                )
            }
            Warning::RevaluedSymbol { location, symbol } => {
                write!(
                    f,
                    "{}: warning: the value of {} has been redeclared",
                    location, symbol
                )
            }
            Warning::RestartedSymbol { location } => {
                write!(
                    f,
                    "{}: warning: the start symbol has been redeclared",
                    location
                )
            }
            Warning::PrecRedeclared { location } => {
                write!(f, "{}: warning: conflicting %prec specifiers", location)
            }
            Warning::DollarWarning { location, index } => {
                write!(
                    f,
                    "{}: warning: ${} references beyond the end of the current rule",
                    location, index
                )
            }
            Warning::UntypedLhs { location } => {
                write!(f, "{}: warning: $$ is untyped", location)
            }
            Warning::UntypedRhs {
                location,
                index,
                symbol,
            } => {
                write!(
                    f,
                    "{}: warning: ${} ({}) is untyped",
                    location, index, symbol
                )
            }
            Warning::DefaultActionWarning { location } => {
                write!(
                    f,
                    "{}: warning: the default action assigns an undefined value to $$",
                    location
                )
            }
            Warning::UndefinedSymbol { symbol } => {
                write!(f, "warning: the symbol {} is undefined", symbol)
            }
            Warning::UnusedRule { rule, rule_number } => {
                write!(
                    f,
                    "warning: rule {} ({}) is never reduced",
                    rule, rule_number
                )
            }
            Warning::ShiftReduceConflict {
                state,
                shift_state,
                reduce_rule,
                symbol,
            } => {
                write!(
                    f,
                    "{}: shift/reduce conflict (shift {}, reduce {}) on {}",
                    state, shift_state, reduce_rule, symbol
                )
            }
            Warning::ReduceReduceConflict {
                state,
                rule1,
                rule2,
                symbol,
            } => {
                write!(
                    f,
                    "{}: reduce/reduce conflict (reduce {}, reduce {}) on {}",
                    state, rule1, rule2, symbol
                )
            }
        }
    }
}

/// Diagnostics collector for warnings.
#[derive(Debug, Default)]
pub struct Diagnostics {
    warnings: Vec<Warning>,
}

impl Diagnostics {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a warning to the diagnostics.
    pub fn warn(&mut self, warning: Warning) {
        self.warnings.push(warning);
    }

    /// Get all collected warnings.
    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }

    /// Check if any warnings were collected.
    pub fn has_warnings(&self) -> bool {
        !self.warnings.is_empty()
    }

    /// Print all warnings to stderr.
    pub fn print_warnings(&self) {
        for warning in &self.warnings {
            eprintln!("{}", warning);
        }
    }

    /// Get count of shift/reduce conflicts.
    pub fn sr_conflicts(&self) -> usize {
        self.warnings
            .iter()
            .filter(|w| matches!(w, Warning::ShiftReduceConflict { .. }))
            .count()
    }

    /// Get count of reduce/reduce conflicts.
    pub fn rr_conflicts(&self) -> usize {
        self.warnings
            .iter()
            .filter(|w| matches!(w, Warning::ReduceReduceConflict { .. }))
            .count()
    }
}

/// Result type alias for jay operations.
pub type Result<T> = std::result::Result<T, JayError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_location_display() {
        let loc = Location::new("test.y", 10, 5);
        assert_eq!(loc.to_string(), "test.y:10:5");
    }

    #[test]
    fn test_source_snippet_format() {
        let snippet = SourceSnippet::new("  int x = 42;", 6);
        let formatted = snippet.format();
        assert!(formatted.contains("int x = 42;"));
        assert!(formatted.contains("      ^"));
    }

    #[test]
    fn test_source_snippet_with_tab() {
        let snippet = SourceSnippet::new("\tint x;", 5);
        let formatted = snippet.format();
        // Tab should be preserved in caret line
        assert!(formatted.contains('\t'));
    }

    #[test]
    fn test_diagnostics() {
        let mut diag = Diagnostics::new();
        assert!(!diag.has_warnings());

        diag.warn(Warning::UndefinedSymbol {
            symbol: "foo".to_string(),
        });

        assert!(diag.has_warnings());
        assert_eq!(diag.warnings().len(), 1);
    }

    #[test]
    fn test_jay_error_display() {
        let err = JayError::fatal("something went wrong");
        assert_eq!(err.to_string(), "fatal: something went wrong");

        let err = JayError::open_error("/path/to/file");
        assert!(err.to_string().contains("cannot open"));
    }
}
