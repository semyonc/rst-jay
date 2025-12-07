//! Grammar analysis for LR construction.
//!
//! This module provides analysis data structures that are computed from
//! the grammar and used during LR automaton construction.

use crate::BitSet;

use super::rule::{Grammar, RuleId};
use super::symbol::SymbolId;

/// Analyzed grammar data for LR construction.
///
/// This structure contains the flattened rule data and precomputed
/// analysis information needed for efficient LR(0) construction.
#[derive(Debug)]
pub struct GrammarAnalysis {
    /// Flattened array of all RHS symbols.
    /// Each rule's RHS is stored sequentially, terminated by a negative
    /// value (-rule_id - 1) to mark the end.
    pub ritem: Vec<i16>,

    /// Index into ritem where each rule's RHS starts.
    /// rrhs[rule_id] gives the starting index in ritem for that rule.
    pub rrhs: Vec<usize>,

    /// LHS symbol for each rule (for quick lookup).
    pub rlhs: Vec<SymbolId>,

    /// For each non-terminal, the list of rules that have it as LHS.
    /// derives[symbol_id] = [rule_id1, rule_id2, ...]
    pub derives: Vec<Vec<RuleId>>,

    /// Which symbols can derive epsilon (empty string).
    pub nullable: Vec<bool>,

    /// Total number of items (length of ritem).
    pub nitems: usize,
}

impl GrammarAnalysis {
    /// Compute analysis data from a grammar.
    pub fn new(grammar: &Grammar) -> Self {
        let nsyms = grammar.symbols.len();
        let nrules = grammar.num_rules();

        // Build ritem and rrhs arrays
        let mut ritem = Vec::new();
        let mut rrhs = Vec::with_capacity(nrules + 1);
        let mut rlhs = Vec::with_capacity(nrules);

        for (rule_id, rule) in grammar.iter_rules() {
            rrhs.push(ritem.len());
            rlhs.push(rule.lhs);

            // Add RHS symbols
            for &sym in &rule.rhs {
                ritem.push(sym.0 as i16);
            }

            // Mark end of rule with negative value
            ritem.push(-(rule_id.0 as i16) - 1);
        }

        // Add sentinel at end
        rrhs.push(ritem.len());

        let nitems = ritem.len();

        // Compute derives: for each non-terminal, which rules derive from it
        let mut derives: Vec<Vec<RuleId>> = vec![Vec::new(); nsyms];
        for (rule_id, rule) in grammar.iter_rules() {
            derives[rule.lhs.index()].push(rule_id);
        }

        // Compute nullable symbols
        let nullable = compute_nullable(grammar, &ritem, &rrhs, &rlhs);

        Self {
            ritem,
            rrhs,
            rlhs,
            derives,
            nullable,
            nitems,
        }
    }

    /// Get the symbol at an ritem index, or None if it's a rule end marker.
    #[inline]
    pub fn ritem_symbol(&self, index: usize) -> Option<SymbolId> {
        let val = self.ritem[index];
        if val >= 0 {
            Some(SymbolId(val as u16))
        } else {
            None
        }
    }

    /// Get the rule ID from a rule end marker.
    #[inline]
    pub fn ritem_rule(&self, index: usize) -> Option<RuleId> {
        let val = self.ritem[index];
        if val < 0 {
            Some(RuleId((-val - 1) as u16))
        } else {
            None
        }
    }

    /// Check if a symbol is nullable.
    #[inline]
    pub fn is_nullable(&self, symbol: SymbolId) -> bool {
        self.nullable.get(symbol.index()).copied().unwrap_or(false)
    }

    /// Get the rules that derive from a non-terminal.
    pub fn rules_for(&self, symbol: SymbolId) -> &[RuleId] {
        &self.derives[symbol.index()]
    }

    /// Get the starting ritem index for a rule.
    #[inline]
    pub fn rule_start(&self, rule: RuleId) -> usize {
        self.rrhs[rule.index()]
    }

    /// Get the ritem index past the end of a rule (at the end marker).
    #[inline]
    pub fn rule_end(&self, rule: RuleId) -> usize {
        self.rrhs[rule.index() + 1] - 1
    }
}

/// Compute which symbols can derive epsilon (empty string).
fn compute_nullable(
    grammar: &Grammar,
    ritem: &[i16],
    rrhs: &[usize],
    rlhs: &[SymbolId],
) -> Vec<bool> {
    let nsyms = grammar.symbols.len();
    let mut nullable = vec![false; nsyms];

    // Iterate until no changes
    let mut changed = true;
    while changed {
        changed = false;

        for (rule_id, _rule) in grammar.iter_rules() {
            let lhs = rlhs[rule_id.index()];

            // Skip if already nullable
            if nullable[lhs.index()] {
                continue;
            }

            // Check if all RHS symbols are nullable
            let start = rrhs[rule_id.index()];
            let end = rrhs[rule_id.index() + 1] - 1; // -1 to exclude end marker

            let mut all_nullable = true;
            for i in start..end {
                let val = ritem[i];
                if val >= 0 {
                    let sym = SymbolId(val as u16);
                    if !nullable[sym.index()] {
                        all_nullable = false;
                        break;
                    }
                }
            }

            if all_nullable {
                nullable[lhs.index()] = true;
                changed = true;
            }
        }
    }

    nullable
}

/// First set computation for the grammar.
///
/// This computes which terminals can begin strings derived from each symbol.
#[derive(Debug)]
pub struct FirstSets {
    /// First set for each symbol.
    /// first[symbol_id] = set of terminal IDs that can start strings from this symbol
    pub first: Vec<BitSet>,

    /// Number of terminals.
    pub ntokens: usize,
}

impl FirstSets {
    /// Compute FIRST sets for all symbols.
    pub fn new(grammar: &Grammar, analysis: &GrammarAnalysis) -> Self {
        let nsyms = grammar.symbols.len();
        let ntokens = grammar.num_terminals();

        // Initialize: terminals have themselves in their FIRST set
        let mut first: Vec<BitSet> = (0..nsyms)
            .map(|i| {
                let mut set = BitSet::new(ntokens);
                if i < ntokens {
                    set.insert(i);
                }
                set
            })
            .collect();

        // Iterate until no changes
        let mut changed = true;
        while changed {
            changed = false;

            for (_rule_id, rule) in grammar.iter_rules() {
                let lhs = rule.lhs.index();

                // Add FIRST of each RHS symbol until we hit a non-nullable
                for &sym_id in &rule.rhs {
                    let sym = sym_id.index();

                    // Add FIRST(sym) to FIRST(lhs)
                    // We need to clone to avoid borrow issues
                    let sym_first = first[sym].clone();
                    if first[lhs].union_with(&sym_first) {
                        changed = true;
                    }

                    // Stop if this symbol is not nullable
                    if !analysis.is_nullable(sym_id) {
                        break;
                    }
                }
            }
        }

        Self { first, ntokens }
    }

    /// Get the FIRST set for a symbol.
    pub fn get(&self, symbol: SymbolId) -> &BitSet {
        &self.first[symbol.index()]
    }

    /// Compute FIRST for a sequence of symbols.
    pub fn first_of_sequence(&self, symbols: &[SymbolId], analysis: &GrammarAnalysis) -> BitSet {
        let mut result = BitSet::new(self.ntokens);

        for &sym in symbols {
            result.union_with(&self.first[sym.index()]);
            if !analysis.is_nullable(sym) {
                break;
            }
        }

        result
    }
}

// Add methods to Grammar for convenient access
impl Grammar {
    /// Get the ritem array from analysis.
    pub fn ritem(&self) -> Vec<i16> {
        let analysis = GrammarAnalysis::new(self);
        analysis.ritem
    }

    /// Get the rrhs array from analysis.
    pub fn rrhs(&self) -> Vec<usize> {
        let analysis = GrammarAnalysis::new(self);
        analysis.rrhs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grammar::GrammarExt;

    fn make_test_grammar() -> Grammar {
        let mut grammar = Grammar::new();

        // expr -> expr '+' term | term
        grammar
            .build_rule("expr")
            .symbol("expr")
            .literal('+')
            .symbol("term")
            .build();
        grammar.build_rule("expr").symbol("term").build();

        // term -> NUMBER
        grammar.build_rule("term").terminal("NUMBER").build();

        // Add augmented start
        let start = grammar.symbols.get("expr").unwrap();
        grammar.add_augmented_start_rule(start);
        grammar.finalize();

        grammar
    }

    #[test]
    fn test_grammar_analysis() {
        let grammar = make_test_grammar();
        let analysis = GrammarAnalysis::new(&grammar);

        // Should have 4 rules (augmented + 3 user rules)
        assert_eq!(analysis.rlhs.len(), 4);
        assert_eq!(analysis.rrhs.len(), 5); // nrules + 1

        // ritem should have all symbols plus end markers
        assert!(!analysis.ritem.is_empty());
    }

    #[test]
    fn test_nullable() {
        let mut grammar = Grammar::new();

        // opt -> /* empty */ | FOO
        grammar.build_rule("opt").build(); // empty rule
        grammar.build_rule("opt").terminal("FOO").build();

        // req -> BAR
        grammar.build_rule("req").terminal("BAR").build();

        let start = grammar.symbols.get("opt").unwrap();
        grammar.add_augmented_start_rule(start);
        grammar.finalize();

        let analysis = GrammarAnalysis::new(&grammar);

        let opt_id = grammar.symbols.get("opt").unwrap();
        let req_id = grammar.symbols.get("req").unwrap();

        assert!(analysis.is_nullable(opt_id));
        assert!(!analysis.is_nullable(req_id));
    }

    #[test]
    fn test_derives() {
        let grammar = make_test_grammar();
        let analysis = GrammarAnalysis::new(&grammar);

        let expr_id = grammar.symbols.get("expr").unwrap();
        let rules = analysis.rules_for(expr_id);

        // expr has 2 rules
        assert_eq!(rules.len(), 2);
    }

    #[test]
    fn test_ritem_access() {
        let grammar = make_test_grammar();
        let analysis = GrammarAnalysis::new(&grammar);

        // First rule is augmented: $accept -> expr $end
        let start = analysis.rule_start(RuleId::new(0));

        // First symbol should be 'expr'
        let sym = analysis.ritem_symbol(start);
        assert!(sym.is_some());

        // After the rule's symbols, should be end marker
        let end = analysis.rule_end(RuleId::new(0));
        let rule = analysis.ritem_rule(end);
        assert_eq!(rule, Some(RuleId::new(0)));
    }

    #[test]
    fn test_first_sets() {
        let grammar = make_test_grammar();
        let analysis = GrammarAnalysis::new(&grammar);
        let first = FirstSets::new(&grammar, &analysis);

        let expr_id = grammar.symbols.get("expr").unwrap();
        let number_id = grammar.symbols.get("NUMBER").unwrap();

        // FIRST(expr) should include NUMBER
        let expr_first = first.get(expr_id);
        assert!(expr_first.contains(number_id.index()));
    }
}
