//! LR(0) automaton construction.
//!
//! This module implements the LR(0) state machine construction algorithm.
//! It builds the states, shift transitions, and reduction actions.

use std::collections::HashMap;

use crate::grammar::{Grammar, GrammarAnalysis, SymbolId};
use crate::{BitMatrix, BitSet};

use super::state::{Automaton, Item, Reductions, Shifts, State, StateId};

/// Maximum number of states allowed.
const MAX_STATES: usize = 32767;

/// Builder for constructing the LR(0) automaton.
pub struct Lr0Builder<'a> {
    grammar: &'a Grammar,
    analysis: GrammarAnalysis,

    /// First-derives relation: for each non-terminal, which rules can start
    /// strings derived from it (considering epsilon transitions).
    first_derives: BitMatrix,

    /// States being built.
    states: Vec<State>,

    /// Map from kernel items to state ID (for duplicate detection).
    state_map: HashMap<Vec<Item>, StateId>,

    /// Shifts for each state.
    shifts: Vec<Shifts>,

    /// Reductions for each state.
    reductions: Vec<Reductions>,

    /// Item set workspace (to avoid allocations).
    itemset: Vec<Item>,

    /// Rule set workspace for closure.
    ruleset: BitSet,
}

impl<'a> Lr0Builder<'a> {
    /// Create a new LR(0) builder for the given grammar.
    pub fn new(grammar: &'a Grammar) -> Self {
        let analysis = GrammarAnalysis::new(grammar);
        let nrules = grammar.num_rules();
        let nvars = grammar.num_non_terminals();
        let ntokens = grammar.num_terminals();

        // Compute first_derives relation
        let first_derives = compute_first_derives(grammar, &analysis, nvars, nrules, ntokens);

        Self {
            grammar,
            analysis,
            first_derives,
            states: Vec::new(),
            state_map: HashMap::new(),
            shifts: Vec::new(),
            reductions: Vec::new(),
            itemset: Vec::new(),
            ruleset: BitSet::new(nrules),
        }
    }

    /// Build the LR(0) automaton.
    pub fn build(mut self) -> Automaton {
        // Initialize with the start state
        self.initialize_start_state();

        // Process states until we've handled them all
        let mut state_idx = 0;
        while state_idx < self.states.len() {
            let state_id = StateId::new(state_idx as u16);

            // Compute closure of kernel items
            let kernel_items: Vec<Item> = self.states[state_idx].items.clone();
            self.compute_closure(&kernel_items);

            // Save reductions from complete items
            self.save_reductions(state_id);

            // Compute goto for each symbol and create new states
            self.compute_gotos(state_id);

            state_idx += 1;
        }

        Automaton {
            states: self.states,
            shifts: self.shifts,
            reductions: self.reductions,
        }
    }

    /// Initialize the start state with items from rules deriving the start symbol.
    fn initialize_start_state(&mut self) {
        let _start_symbol = self
            .grammar
            .start_symbol()
            .expect("grammar has no start symbol");

        // Get rules that derive from the augmented start ($accept)
        // The augmented rule is: $accept -> start_symbol $end
        // We want the item: $accept -> . start_symbol $end
        // which is at ritem index 0 (rrhs[0])

        let mut kernel_items = Vec::new();

        // Add item for rule 0 (augmented start rule)
        let start_pos = self.analysis.rrhs[0];
        kernel_items.push(Item::new(start_pos as u16));

        // Create the initial state
        let state_id = StateId::new(0);
        let state = State::new(state_id, kernel_items.clone(), None);

        self.states.push(state);
        self.state_map.insert(kernel_items, state_id);
        self.shifts.push(Shifts::new(state_id));
        self.reductions.push(Reductions::new(state_id));
    }

    /// Compute the closure of a set of kernel items.
    ///
    /// The closure adds items for all rules that can be started when the
    /// dot is before a non-terminal.
    fn compute_closure(&mut self, kernel: &[Item]) {
        self.itemset.clear();
        self.ruleset.clear();

        let ntokens = self.grammar.num_terminals();
        let nrules = self.grammar.num_rules();

        // Add kernel items and mark their closure rules
        for &item in kernel {
            self.itemset.push(item);

            // If dot is before a non-terminal, add its first-derives
            if let Some(sym) = self.analysis.ritem_symbol(item.index()) {
                if self.grammar.symbols.is_non_terminal(sym) {
                    // Get first_derives for this non-terminal
                    let var_index = sym.index() - ntokens;
                    for rule_idx in self.first_derives.row_iter(var_index) {
                        self.ruleset.insert(rule_idx);
                    }
                }
            }
        }

        // Add items for rules in the closure
        for rule_idx in 0..nrules {
            if self.ruleset.contains(rule_idx) {
                let rule_start = self.analysis.rrhs[rule_idx];
                let item = Item::new(rule_start as u16);

                // Add to itemset in sorted order
                let pos = self.itemset.iter().position(|&i| i >= item);
                match pos {
                    Some(p) if self.itemset[p] == item => {} // Already present
                    Some(p) => self.itemset.insert(p, item),
                    None => self.itemset.push(item),
                }
            }
        }
    }

    /// Save reductions for complete items in the current closure.
    fn save_reductions(&mut self, state_id: StateId) {
        let reductions = &mut self.reductions[state_id.index()];

        for &item in &self.itemset {
            // Check if this item is complete (dot at end)
            if let Some(rule_id) = self.analysis.ritem_rule(item.index()) {
                reductions.add(rule_id);
            }
        }
    }

    /// Compute goto transitions and create new states.
    fn compute_gotos(&mut self, state_id: StateId) {
        use crate::grammar::symbol::well_known;

        // Group items by the symbol after the dot
        let mut symbol_items: HashMap<SymbolId, Vec<Item>> = HashMap::new();

        for &item in &self.itemset {
            if let Some(sym) = self.analysis.ritem_symbol(item.index()) {
                // Skip $end (symbol 0) to avoid creating an accept state.
                // This matches the C version which checks `if (symbol > 0)`.
                if sym == well_known::END {
                    continue;
                }
                // Create new item with dot advanced
                let new_item = Item::new((item.index() + 1) as u16);
                symbol_items.entry(sym).or_default().push(new_item);
            }
        }

        // Sort symbols for deterministic output
        let mut symbols: Vec<_> = symbol_items.keys().copied().collect();
        symbols.sort_by_key(|s| s.0);

        // Create transitions
        for sym in symbols {
            let mut kernel: Vec<Item> = symbol_items.remove(&sym).unwrap();
            kernel.sort();

            // Check if this state already exists
            let target_id = if let Some(&existing) = self.state_map.get(&kernel) {
                existing
            } else {
                // Create new state
                if self.states.len() >= MAX_STATES {
                    panic!("too many states");
                }

                let new_id = StateId::new(self.states.len() as u16);
                let new_state = State::new(new_id, kernel.clone(), Some(sym));

                self.states.push(new_state);
                self.state_map.insert(kernel, new_id);
                self.shifts.push(Shifts::new(new_id));
                self.reductions.push(Reductions::new(new_id));

                new_id
            };

            // Add shift/goto transition
            self.shifts[state_id.index()].add(sym, target_id);
        }
    }
}

/// Compute the first-derives relation.
///
/// For each non-terminal A, first_derives[A] contains the rules that can
/// begin a derivation from A. This includes epsilon closure.
fn compute_first_derives(
    grammar: &Grammar,
    analysis: &GrammarAnalysis,
    nvars: usize,
    nrules: usize,
    ntokens: usize,
) -> BitMatrix {
    // First compute EFF (Epsilon-Free Firsts) - which non-terminals can
    // start derivations from each non-terminal
    let mut eff = BitMatrix::new(nvars, nvars);

    for (_rule_id, rule) in grammar.iter_rules() {
        if rule.rhs.is_empty() {
            continue;
        }

        let lhs_var = rule.lhs.index().saturating_sub(ntokens);
        let first_sym = rule.rhs[0];

        if grammar.symbols.is_non_terminal(first_sym) {
            let first_var = first_sym.index() - ntokens;
            eff.set(lhs_var, first_var);
        }
    }

    // Compute reflexive transitive closure
    eff.reflexive_transitive_closure();

    // Now compute first_derives: which rules can start from each non-terminal
    let mut first_derives = BitMatrix::new(nvars, nrules);

    for var in 0..nvars {
        // For each non-terminal B in EFF[var], add rules that derive from B
        for target_var in eff.row_iter(var) {
            let target_sym = SymbolId::new((target_var + ntokens) as u16);

            for &rule_id in analysis.rules_for(target_sym) {
                first_derives.set(var, rule_id.index());
            }
        }
    }

    first_derives
}

/// Build an LR(0) automaton from a grammar.
pub fn build_lr0(grammar: &Grammar) -> Automaton {
    let builder = Lr0Builder::new(grammar);
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grammar::GrammarExt;

    fn make_simple_grammar() -> Grammar {
        let mut grammar = Grammar::new();

        // S -> E
        // E -> E '+' T | T
        // T -> 'n'

        grammar.build_rule("S").symbol("E").build();
        grammar
            .build_rule("E")
            .symbol("E")
            .literal('+')
            .symbol("T")
            .build();
        grammar.build_rule("E").symbol("T").build();
        grammar.build_rule("T").literal('n').build();

        let start = grammar.symbols.get("S").unwrap();
        grammar.add_augmented_start_rule(start);
        grammar.finalize();

        grammar
    }

    #[test]
    fn test_build_lr0_simple() {
        let grammar = make_simple_grammar();
        let automaton = build_lr0(&grammar);

        // Should have created some states
        assert!(automaton.num_states() > 0);

        // State 0 should have shifts
        let shifts = automaton.state_shifts(StateId::new(0));
        assert!(!shifts.is_empty());
    }

    #[test]
    fn test_lr0_states() {
        let grammar = make_simple_grammar();
        let automaton = build_lr0(&grammar);

        // Print for debugging
        if cfg!(debug_assertions) {
            automaton.dump(&grammar);
        }

        // Verify state 0 exists
        let state0 = automaton.state(StateId::new(0));
        assert_eq!(state0.id, StateId::new(0));
        assert!(state0.accessing_symbol.is_none());
    }

    #[test]
    fn test_lr0_reductions() {
        let grammar = make_simple_grammar();
        let automaton = build_lr0(&grammar);

        // Find a state with reductions
        let mut has_reductions = false;
        for state in &automaton.states {
            let reds = automaton.state_reductions(state.id);
            if !reds.is_empty() {
                has_reductions = true;
                break;
            }
        }

        assert!(
            has_reductions,
            "should have at least one state with reductions"
        );
    }

    #[test]
    fn test_lr0_with_empty_rule() {
        let mut grammar = Grammar::new();

        // S -> A
        // A -> /* empty */ | 'a'
        grammar.build_rule("S").symbol("A").build();
        grammar.build_rule("A").build(); // empty
        grammar.build_rule("A").literal('a').build();

        let start = grammar.symbols.get("S").unwrap();
        grammar.add_augmented_start_rule(start);
        grammar.finalize();

        let automaton = build_lr0(&grammar);

        // Should handle empty rules correctly
        assert!(automaton.num_states() > 0);
    }

    #[test]
    fn test_lr0_expression_grammar() {
        let mut grammar = Grammar::new();

        // Classic expression grammar
        // expr -> expr '+' term | term
        // term -> term '*' factor | factor
        // factor -> '(' expr ')' | NUMBER

        grammar
            .build_rule("expr")
            .symbol("expr")
            .literal('+')
            .symbol("term")
            .build();
        grammar.build_rule("expr").symbol("term").build();

        grammar
            .build_rule("term")
            .symbol("term")
            .literal('*')
            .symbol("factor")
            .build();
        grammar.build_rule("term").symbol("factor").build();

        grammar
            .build_rule("factor")
            .literal('(')
            .symbol("expr")
            .literal(')')
            .build();
        grammar.build_rule("factor").terminal("NUMBER").build();

        let start = grammar.symbols.get("expr").unwrap();
        grammar.add_augmented_start_rule(start);
        grammar.finalize();

        let automaton = build_lr0(&grammar);

        // Expression grammar typically produces ~12-16 states
        assert!(
            automaton.num_states() >= 10,
            "expected at least 10 states, got {}",
            automaton.num_states()
        );
    }
}
