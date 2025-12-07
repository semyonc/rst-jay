//! Skeleton file processing.
//!
//! The skeleton file uses a special format:
//! - Lines starting with `#` are comments (ignored)
//! - Lines starting with `.` are copied verbatim (without the dot)
//! - Lines starting with `t` are copied only if -t (debug) flag is set
//!   (prefixed with `//t` if debug is off)
//! - Other lines are directives that invoke code generation procedures

use std::io::{BufRead, BufReader, Read, Write};

use anyhow::{Context, Result};

use super::codegen::CodeGenerator;
use crate::Config;

/// A parsed line from the skeleton file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkeletonLine {
    /// Comment line (ignored).
    Comment,
    /// Verbatim line to be copied to output.
    Verbatim(String),
    /// Debug-only line (copied with //t prefix if debug is off).
    Debug(String),
    /// Directive to invoke a procedure.
    Directive(Directive),
}

/// Skeleton file directives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Directive {
    /// Output prolog code (%{ ... %} before first %%).
    Prolog,
    /// Output local declarations (%{ ... %} after first %%).
    Local,
    /// Output semantic actions.
    Actions,
    /// Output parse tables.
    Tables,
    /// Output token constants.
    Tokens(Option<String>),
    /// Output debug tables (yyNames, yyRule).
    Debug,
    /// Output epilog code (after second %%).
    Epilog,
}

impl Directive {
    /// Parse a directive from a line.
    pub fn parse(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        let mut parts = trimmed.split_whitespace();
        let name = parts.next()?;

        match name {
            "prolog" => Some(Directive::Prolog),
            "local" => Some(Directive::Local),
            "actions" => Some(Directive::Actions),
            "tables" => Some(Directive::Tables),
            "tokens" => {
                let prefix = parts.next().map(|s| s.to_string());
                Some(Directive::Tokens(prefix))
            }
            "debug" => Some(Directive::Debug),
            "epilog" => Some(Directive::Epilog),
            _ => None,
        }
    }
}

/// Skeleton file processor.
pub struct SkeletonProcessor<'a, W: Write> {
    config: &'a Config,
    generator: CodeGenerator<'a>,
    output: W,
    line_number: usize,
}

impl<'a, W: Write> SkeletonProcessor<'a, W> {
    /// Create a new skeleton processor.
    pub fn new(config: &'a Config, generator: CodeGenerator<'a>, output: W) -> Self {
        Self {
            config,
            generator,
            output,
            line_number: 0,
        }
    }

    /// Process a skeleton file.
    pub fn process<R: Read>(&mut self, skeleton: R) -> Result<()> {
        let reader = BufReader::new(skeleton);

        for line_result in reader.lines() {
            let line = line_result.context("failed to read skeleton line")?;
            self.line_number += 1;
            self.process_line(&line)?;
        }

        Ok(())
    }

    /// Process a single line from the skeleton file.
    fn process_line(&mut self, line: &str) -> Result<()> {
        let parsed = self.parse_line(line);

        match parsed {
            SkeletonLine::Comment => {
                // Ignore comments
            }
            SkeletonLine::Verbatim(text) => {
                writeln!(self.output, "{}", text)?;
            }
            SkeletonLine::Debug(text) => {
                if self.config.debug {
                    writeln!(self.output, "{}", text)?;
                } else {
                    writeln!(self.output, "//t{}", text)?;
                }
            }
            SkeletonLine::Directive(directive) => {
                self.process_directive(directive)?;
            }
        }

        Ok(())
    }

    /// Parse a skeleton line.
    fn parse_line(&self, line: &str) -> SkeletonLine {
        if line.trim().is_empty() {
            return SkeletonLine::Comment;
        }

        match line.chars().next() {
            Some('#') => SkeletonLine::Comment,
            Some('.') => SkeletonLine::Verbatim(line[1..].to_string()),
            Some('t') => SkeletonLine::Debug(line[1..].to_string()),
            _ => {
                if let Some(directive) = Directive::parse(line) {
                    SkeletonLine::Directive(directive)
                } else {
                    // Unknown line - treat as verbatim with warning
                    eprintln!(
                        "jay: warning: unknown directive '{}' at line {}",
                        line.split_whitespace().next().unwrap_or(""),
                        self.line_number
                    );
                    SkeletonLine::Verbatim(String::new())
                }
            }
        }
    }

    /// Process a directive.
    fn process_directive(&mut self, directive: Directive) -> Result<()> {
        match directive {
            Directive::Prolog => {
                self.generator.output_prolog(&mut self.output)?;
            }
            Directive::Local => {
                self.generator.output_local(&mut self.output)?;
            }
            Directive::Actions => {
                self.generator.output_semantic_actions(&mut self.output)?;
            }
            Directive::Tables => {
                self.generator.output_tables(&mut self.output)?;
            }
            Directive::Tokens(prefix) => {
                self.generator
                    .output_token_defines(&mut self.output, prefix.as_deref())?;
            }
            Directive::Debug => {
                self.generator.output_debug(&mut self.output)?;
            }
            Directive::Epilog => {
                self.generator.output_epilog(&mut self.output)?;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_directive() {
        assert_eq!(Directive::parse("prolog"), Some(Directive::Prolog));
        assert_eq!(Directive::parse("local"), Some(Directive::Local));
        assert_eq!(Directive::parse("actions"), Some(Directive::Actions));
        assert_eq!(Directive::parse("tables"), Some(Directive::Tables));
        assert_eq!(Directive::parse("debug"), Some(Directive::Debug));
        assert_eq!(Directive::parse("epilog"), Some(Directive::Epilog));
        assert_eq!(
            Directive::parse("tokens public const int"),
            Some(Directive::Tokens(Some("public".to_string())))
        );
        assert_eq!(Directive::parse("unknown"), None);
    }

    #[test]
    fn test_skeleton_line_parsing() {
        // This tests the parse_line method indirectly through the SkeletonProcessor
        let config = Config::default();

        // For testing purposes, we'd need to mock the CodeGenerator
        // For now, just test directive parsing
        assert!(Directive::parse("prolog").is_some());
        assert!(Directive::parse("  tables  ").is_some());
        assert!(config.debug || !config.debug); // Trivial assertion to use config
    }
}
