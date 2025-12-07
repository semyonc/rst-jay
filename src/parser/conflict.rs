//! Conflict detection and resolution.
//!
//! This module provides types for representing and reporting parser conflicts.

use std::fmt;

use crate::grammar::{Grammar, RuleId, SymbolId};
use crate::lr::StateId;

/// The kind of conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    /// Shift/reduce conflict.
    ShiftReduce {
        /// The state to shift to.
        shift_state: StateId,
        /// The rule to reduce by.
        reduce_rule: RuleId,
    },
    /// Reduce/reduce conflict.
    ReduceReduce {
        /// First rule (lower number, preferred).
        rule1: RuleId,
        /// Second rule (higher number, suppressed).
        rule2: RuleId,
    },
}

/// How a conflict was resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictResolution {
    /// Shift preferred by default (no precedence).
    ShiftDefault,
    /// Shift preferred by higher precedence.
    ShiftByPrecedence,
    /// Shift preferred by right associativity.
    ShiftByAssociativity,
    /// Reduce preferred by higher precedence.
    ReduceByPrecedence,
    /// Reduce preferred by left associativity.
    ReduceByAssociativity,
    /// Both suppressed due to non-associativity.
    NonAssocError,
    /// First rule preferred by default (lower rule number).
    FirstRuleDefault,
    /// Accept preferred over reduce in final state.
    AcceptPreferred,
}

impl ConflictResolution {
    /// Check if this resolution was done by precedence/associativity.
    pub fn is_resolved_by_prec(&self) -> bool {
        matches!(
            self,
            ConflictResolution::ShiftByPrecedence
                | ConflictResolution::ShiftByAssociativity
                | ConflictResolution::ReduceByPrecedence
                | ConflictResolution::ReduceByAssociativity
                | ConflictResolution::NonAssocError
        )
    }

    /// Check if this is a default (unresolved) conflict.
    pub fn is_default(&self) -> bool {
        matches!(
            self,
            ConflictResolution::ShiftDefault | ConflictResolution::FirstRuleDefault
        )
    }
}

impl fmt::Display for ConflictResolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConflictResolution::ShiftDefault => write!(f, "shift (default)"),
            ConflictResolution::ShiftByPrecedence => write!(f, "shift (precedence)"),
            ConflictResolution::ShiftByAssociativity => write!(f, "shift (right associativity)"),
            ConflictResolution::ReduceByPrecedence => write!(f, "reduce (precedence)"),
            ConflictResolution::ReduceByAssociativity => write!(f, "reduce (left associativity)"),
            ConflictResolution::NonAssocError => write!(f, "error (non-associative)"),
            ConflictResolution::FirstRuleDefault => write!(f, "first rule (default)"),
            ConflictResolution::AcceptPreferred => write!(f, "accept (final state)"),
        }
    }
}

/// A parser conflict.
#[derive(Debug, Clone)]
pub struct Conflict {
    /// The state where the conflict occurs.
    pub state: StateId,
    /// The lookahead symbol causing the conflict.
    pub symbol: SymbolId,
    /// The kind of conflict.
    pub kind: ConflictKind,
    /// How the conflict was resolved.
    pub resolution: ConflictResolution,
}

impl Conflict {
    /// Check if this is a shift/reduce conflict.
    pub fn is_shift_reduce(&self) -> bool {
        matches!(self.kind, ConflictKind::ShiftReduce { .. })
    }

    /// Check if this is a reduce/reduce conflict.
    pub fn is_reduce_reduce(&self) -> bool {
        matches!(self.kind, ConflictKind::ReduceReduce { .. })
    }

    /// Format the conflict for display.
    pub fn format(&self, grammar: &Grammar) -> String {
        let symbol_name = grammar.symbols.name(self.symbol);

        match &self.kind {
            ConflictKind::ShiftReduce {
                shift_state,
                reduce_rule,
            } => {
                let rule = grammar.rule(*reduce_rule);
                format!(
                    "state {}: shift/reduce conflict on '{}' (shift to {}, reduce by {})",
                    self.state.index(),
                    symbol_name,
                    shift_state.index(),
                    rule.format(&grammar.symbols)
                )
            }
            ConflictKind::ReduceReduce { rule1, rule2 } => {
                let r1 = grammar.rule(*rule1);
                let r2 = grammar.rule(*rule2);
                format!(
                    "state {}: reduce/reduce conflict on '{}' ({} vs {})",
                    self.state.index(),
                    symbol_name,
                    r1.format(&grammar.symbols),
                    r2.format(&grammar.symbols)
                )
            }
        }
    }
}

/// Summary of conflicts in a parse table.
#[derive(Debug, Default)]
pub struct ConflictSummary {
    /// Total shift/reduce conflicts.
    pub sr_total: u32,
    /// Total reduce/reduce conflicts.
    pub rr_total: u32,
    /// Shift/reduce conflicts resolved by precedence.
    pub sr_resolved: u32,
    /// Reduce/reduce conflicts (always use first rule).
    pub rr_default: u32,
}

impl ConflictSummary {
    /// Create a summary from a list of conflicts.
    pub fn from_conflicts(conflicts: &[Conflict]) -> Self {
        let mut summary = Self::default();

        for conflict in conflicts {
            match conflict.kind {
                ConflictKind::ShiftReduce { .. } => {
                    summary.sr_total += 1;
                    if conflict.resolution.is_resolved_by_prec() {
                        summary.sr_resolved += 1;
                    }
                }
                ConflictKind::ReduceReduce { .. } => {
                    summary.rr_total += 1;
                    summary.rr_default += 1;
                }
            }
        }

        summary
    }

    /// Get the number of unresolved conflicts.
    pub fn unresolved(&self) -> u32 {
        (self.sr_total - self.sr_resolved) + self.rr_total
    }
}

impl fmt::Display for ConflictSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();

        if self.sr_total > 0 {
            if self.sr_total == 1 {
                parts.push("1 shift/reduce conflict".to_string());
            } else {
                parts.push(format!("{} shift/reduce conflicts", self.sr_total));
            }
        }

        if self.rr_total > 0 {
            if self.rr_total == 1 {
                parts.push("1 reduce/reduce conflict".to_string());
            } else {
                parts.push(format!("{} reduce/reduce conflicts", self.rr_total));
            }
        }

        if parts.is_empty() {
            write!(f, "no conflicts")
        } else {
            write!(f, "{}", parts.join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_conflict_resolution_display() {
        assert_eq!(
            ConflictResolution::ShiftDefault.to_string(),
            "shift (default)"
        );
        assert_eq!(
            ConflictResolution::ReduceByPrecedence.to_string(),
            "reduce (precedence)"
        );
    }

    #[test]
    fn test_conflict_summary() {
        let conflicts = vec![
            Conflict {
                state: StateId::new(0),
                symbol: SymbolId::new(0),
                kind: ConflictKind::ShiftReduce {
                    shift_state: StateId::new(1),
                    reduce_rule: RuleId::new(0),
                },
                resolution: ConflictResolution::ShiftDefault,
            },
            Conflict {
                state: StateId::new(1),
                symbol: SymbolId::new(1),
                kind: ConflictKind::ShiftReduce {
                    shift_state: StateId::new(2),
                    reduce_rule: RuleId::new(1),
                },
                resolution: ConflictResolution::ShiftByPrecedence,
            },
        ];

        let summary = ConflictSummary::from_conflicts(&conflicts);
        assert_eq!(summary.sr_total, 2);
        assert_eq!(summary.sr_resolved, 1);
        assert_eq!(summary.rr_total, 0);
    }

    #[test]
    fn test_conflict_summary_display() {
        let mut summary = ConflictSummary::default();
        assert_eq!(summary.to_string(), "no conflicts");

        summary.sr_total = 1;
        assert_eq!(summary.to_string(), "1 shift/reduce conflict");

        summary.sr_total = 3;
        summary.rr_total = 2;
        assert_eq!(
            summary.to_string(),
            "3 shift/reduce conflicts, 2 reduce/reduce conflicts"
        );
    }
}
