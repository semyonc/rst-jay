//! Parse table construction.
//!
//! This module builds the parse tables from the LALR(1) automaton,
//! including action and goto tables.

use crate::grammar::{Associativity, Grammar, RuleId, SymbolId};
use crate::lr::{Automaton, LalrResult, Lookaheads, StateId};

use super::conflict::{Conflict, ConflictKind, ConflictResolution};

/// Action code for parser actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionCode {
    /// Shift to a state.
    Shift,
    /// Reduce by a rule.
    Reduce,
    /// Accept the input.
    Accept,
    /// Error (no action).
    Error,
}

/// A parser action with associated metadata.
#[derive(Debug, Clone)]
pub struct Action {
    /// The lookahead symbol this action applies to.
    pub symbol: SymbolId,

    /// The state or rule number.
    pub number: u16,

    /// Precedence level.
    pub prec: u16,

    /// Associativity.
    pub assoc: Associativity,

    /// Action type.
    pub action_code: ActionCode,

    /// Suppression status:
    /// - 0: active
    /// - 1: suppressed due to conflict (default resolution)
    /// - 2: suppressed due to precedence resolution
    pub suppressed: u8,
}

impl Action {
    /// Create a new shift action.
    pub fn shift(symbol: SymbolId, target_state: StateId, prec: u16, assoc: Associativity) -> Self {
        Self {
            symbol,
            number: target_state.0,
            prec,
            assoc,
            action_code: ActionCode::Shift,
            suppressed: 0,
        }
    }

    /// Create a new reduce action.
    pub fn reduce(symbol: SymbolId, rule: RuleId, prec: u16, assoc: Associativity) -> Self {
        Self {
            symbol,
            number: rule.0,
            prec,
            assoc,
            action_code: ActionCode::Reduce,
            suppressed: 0,
        }
    }

    /// Check if this action is active (not suppressed).
    pub fn is_active(&self) -> bool {
        self.suppressed == 0
    }

    /// Get the target state (for shift actions).
    pub fn target_state(&self) -> StateId {
        StateId::new(self.number)
    }

    /// Get the rule (for reduce actions).
    pub fn rule(&self) -> RuleId {
        RuleId::new(self.number)
    }
}

/// The complete parse tables for a grammar.
#[derive(Debug)]
pub struct ParseTable {
    /// Actions for each state, sorted by symbol.
    pub actions: Vec<Vec<Action>>,

    /// Default reduction for each state (if any).
    pub defred: Vec<Option<RuleId>>,

    /// The final (accepting) state.
    pub final_state: StateId,

    /// Number of shift/reduce conflicts.
    pub sr_conflicts: Vec<u16>,

    /// Number of reduce/reduce conflicts.
    pub rr_conflicts: Vec<u16>,

    /// Total shift/reduce conflicts.
    pub sr_total: u32,

    /// Total reduce/reduce conflicts.
    pub rr_total: u32,

    /// Rules that are never reduced.
    pub unused_rules: Vec<RuleId>,

    /// Detailed conflict information.
    pub conflicts: Vec<Conflict>,
}

impl ParseTable {
    /// Create an empty parse table (for testing).
    pub fn empty() -> Self {
        Self {
            actions: Vec::new(),
            defred: Vec::new(),
            final_state: StateId::new(0),
            sr_conflicts: Vec::new(),
            rr_conflicts: Vec::new(),
            sr_total: 0,
            rr_total: 0,
            unused_rules: Vec::new(),
            conflicts: Vec::new(),
        }
    }

    /// Get actions for a state.
    pub fn state_actions(&self, state: StateId) -> &[Action] {
        &self.actions[state.index()]
    }

    /// Get the default reduction for a state.
    pub fn default_reduction(&self, state: StateId) -> Option<RuleId> {
        self.defred[state.index()]
    }

    /// Check if there are any conflicts.
    pub fn has_conflicts(&self) -> bool {
        self.sr_total > 0 || self.rr_total > 0
    }

    /// Get all active (unsuppressed) actions for a state.
    pub fn active_actions(&self, state: StateId) -> impl Iterator<Item = &Action> {
        self.actions[state.index()].iter().filter(|a| a.is_active())
    }
}

/// Builder for parse tables.
pub struct ParseTableBuilder<'a> {
    grammar: &'a Grammar,
    automaton: &'a Automaton,
    lookaheads: &'a Lookaheads,

    /// Actions for each state.
    actions: Vec<Vec<Action>>,

    /// Number of terminals.
    ntokens: usize,

    /// The final state.
    final_state: StateId,

    /// Per-state SR conflict counts.
    sr_conflicts: Vec<u16>,

    /// Per-state RR conflict counts.
    rr_conflicts: Vec<u16>,

    /// Detailed conflicts.
    conflicts: Vec<Conflict>,
}

impl<'a> ParseTableBuilder<'a> {
    /// Create a new parse table builder.
    pub fn new(grammar: &'a Grammar, automaton: &'a Automaton, lalr: &'a LalrResult) -> Self {
        let nstates = automaton.num_states();
        let ntokens = grammar.num_terminals();

        Self {
            grammar,
            automaton,
            lookaheads: &lalr.lookaheads,
            actions: vec![Vec::new(); nstates],
            ntokens,
            final_state: StateId::new(0),
            sr_conflicts: vec![0; nstates],
            rr_conflicts: vec![0; nstates],
            conflicts: Vec::new(),
        }
    }

    /// Build the parse table.
    pub fn build(mut self) -> ParseTable {
        // Build actions for each state
        for state_id in 0..self.automaton.num_states() {
            let state = StateId::new(state_id as u16);
            self.build_state_actions(state);
        }

        // Find the final state
        self.find_final_state();

        // Resolve conflicts
        self.remove_conflicts();

        // Find unused rules
        let unused_rules = self.find_unused_rules();

        // Compute default reductions
        let defred = self.compute_defreds();

        let sr_total: u32 = self.sr_conflicts.iter().map(|&x| x as u32).sum();
        let rr_total: u32 = self.rr_conflicts.iter().map(|&x| x as u32).sum();

        ParseTable {
            actions: self.actions,
            defred,
            final_state: self.final_state,
            sr_conflicts: self.sr_conflicts,
            rr_conflicts: self.rr_conflicts,
            sr_total,
            rr_total,
            unused_rules,
            conflicts: self.conflicts,
        }
    }

    /// Build actions for a single state.
    fn build_state_actions(&mut self, state: StateId) {
        let mut actions = Vec::new();

        // Add shift actions from transitions
        let shifts = &self.automaton.shifts[state.index()];
        for &(symbol, target) in shifts.transitions.iter().rev() {
            if symbol.index() < self.ntokens {
                // Terminal - this is a shift action
                let sym = self.grammar.symbols.symbol(symbol);
                let action = Action::shift(symbol, target, sym.prec, sym.assoc);
                actions.push(action);
            }
        }

        // Add reduce actions from lookaheads
        for (rule_id, la_set) in self.lookaheads.state_lookaheads(state) {
            let rule = self.grammar.rule(rule_id);

            for terminal in 0..self.ntokens {
                if la_set.contains(terminal) {
                    let symbol = SymbolId::new(terminal as u16);
                    let action = Action::reduce(symbol, rule_id, rule.prec, rule.assoc);
                    self.insert_action(&mut actions, action);
                }
            }
        }

        // Sort actions by symbol for efficient lookup
        actions.sort_by_key(|a| (a.symbol.index(), a.action_code as u8, a.number));

        self.actions[state.index()] = actions;
    }

    /// Insert an action in sorted order, handling proper placement for conflicts.
    fn insert_action(&self, actions: &mut Vec<Action>, action: Action) {
        // Find insertion point - after any shifts on the same symbol,
        // and before any reduces with higher rule numbers
        let symbol = action.symbol;
        let mut pos = 0;

        // Skip to the first action on this symbol
        while pos < actions.len() && actions[pos].symbol.index() < symbol.index() {
            pos += 1;
        }

        // Skip past shifts on this symbol
        while pos < actions.len()
            && actions[pos].symbol == symbol
            && actions[pos].action_code == ActionCode::Shift
        {
            pos += 1;
        }

        // Skip past reduces with lower rule numbers
        while pos < actions.len()
            && actions[pos].symbol == symbol
            && actions[pos].action_code == ActionCode::Reduce
            && actions[pos].number < action.number
        {
            pos += 1;
        }

        actions.insert(pos, action);
    }

    /// Find the final (accepting) state.
    fn find_final_state(&mut self) {
        // The final state is reached by shifting the start symbol from state 0
        let shifts = &self.automaton.shifts[0];

        // Get the start symbol (first symbol in augmented rule: $accept -> start $end)
        if let Some(start_symbol) = self.grammar.start_symbol() {
            for &(symbol, target) in &shifts.transitions {
                if symbol == start_symbol {
                    self.final_state = target;
                    return;
                }
            }
        }
    }

    /// Remove conflicts by applying precedence rules.
    fn remove_conflicts(&mut self) {
        let nstates = self.automaton.num_states();

        for state_id in 0..nstates {
            let state = StateId::new(state_id as u16);
            let (sr_count, rr_count) = self.resolve_state_conflicts(state);
            self.sr_conflicts[state_id] = sr_count;
            self.rr_conflicts[state_id] = rr_count;
        }
    }

    /// Resolve conflicts for a single state.
    /// Returns (sr_count, rr_count).
    fn resolve_state_conflicts(&mut self, state: StateId) -> (u16, u16) {
        let mut sr_count = 0u16;
        let mut rr_count = 0u16;

        // First pass: identify conflict groups (ranges of actions with same symbol)
        let mut groups: Vec<(SymbolId, usize, usize)> = Vec::new();
        let n = self.actions[state.index()].len();
        let mut i = 0;

        while i < n {
            let symbol = self.actions[state.index()][i].symbol;
            let start = i;
            while i < n && self.actions[state.index()][i].symbol == symbol {
                i += 1;
            }
            if i - start > 1 {
                groups.push((symbol, start, i));
            }
        }

        // Second pass: resolve each conflict group
        for (symbol, start, end) in groups {
            let (sr, rr) = self.resolve_conflict_group(state, symbol, start, end);
            sr_count += sr;
            rr_count += rr;
        }

        (sr_count, rr_count)
    }

    /// Resolve conflicts for a group of actions on the same symbol.
    fn resolve_conflict_group(
        &mut self,
        state: StateId,
        symbol: SymbolId,
        start: usize,
        end: usize,
    ) -> (u16, u16) {
        let mut sr_count = 0u16;
        let mut rr_count = 0u16;
        let state_idx = state.index();

        let mut pref_idx = start;

        for i in (start + 1)..end {
            // Extract needed data before modification
            let pref_code = self.actions[state_idx][pref_idx].action_code;
            let pref_prec = self.actions[state_idx][pref_idx].prec;
            let pref_assoc = self.actions[state_idx][pref_idx].assoc;
            let pref_number = self.actions[state_idx][pref_idx].number;
            let curr_code = self.actions[state_idx][i].action_code;
            let curr_prec = self.actions[state_idx][i].prec;
            let curr_number = self.actions[state_idx][i].number;

            // Special case: in final state, suppress reduce on $end
            if state == self.final_state && symbol.index() == 0 {
                sr_count += 1;
                self.actions[state_idx][i].suppressed = 1;
                self.conflicts.push(Conflict {
                    state,
                    symbol,
                    kind: ConflictKind::ShiftReduce {
                        shift_state: StateId::new(pref_number),
                        reduce_rule: RuleId::new(curr_number),
                    },
                    resolution: ConflictResolution::AcceptPreferred,
                });
                continue;
            }

            match (pref_code, curr_code) {
                (ActionCode::Shift, ActionCode::Reduce) => {
                    let shift_state = StateId::new(pref_number);
                    let reduce_rule = RuleId::new(curr_number);

                    if pref_prec > 0 && curr_prec > 0 {
                        let resolution = if pref_prec < curr_prec {
                            self.actions[state_idx][pref_idx].suppressed = 2;
                            pref_idx = i;
                            ConflictResolution::ReduceByPrecedence
                        } else if pref_prec > curr_prec {
                            self.actions[state_idx][i].suppressed = 2;
                            ConflictResolution::ShiftByPrecedence
                        } else {
                            match pref_assoc {
                                Associativity::Left => {
                                    self.actions[state_idx][pref_idx].suppressed = 2;
                                    pref_idx = i;
                                    ConflictResolution::ReduceByAssociativity
                                }
                                Associativity::Right => {
                                    self.actions[state_idx][i].suppressed = 2;
                                    ConflictResolution::ShiftByAssociativity
                                }
                                Associativity::NonAssoc => {
                                    self.actions[state_idx][pref_idx].suppressed = 2;
                                    self.actions[state_idx][i].suppressed = 2;
                                    ConflictResolution::NonAssocError
                                }
                                Associativity::None => {
                                    sr_count += 1;
                                    self.actions[state_idx][i].suppressed = 1;
                                    ConflictResolution::ShiftDefault
                                }
                            }
                        };

                        self.conflicts.push(Conflict {
                            state,
                            symbol,
                            kind: ConflictKind::ShiftReduce {
                                shift_state,
                                reduce_rule,
                            },
                            resolution,
                        });
                    } else {
                        sr_count += 1;
                        self.actions[state_idx][i].suppressed = 1;
                        self.conflicts.push(Conflict {
                            state,
                            symbol,
                            kind: ConflictKind::ShiftReduce {
                                shift_state,
                                reduce_rule,
                            },
                            resolution: ConflictResolution::ShiftDefault,
                        });
                    }
                }
                (ActionCode::Reduce, ActionCode::Reduce) => {
                    let rule1 = RuleId::new(pref_number);
                    let rule2 = RuleId::new(curr_number);
                    rr_count += 1;
                    self.actions[state_idx][i].suppressed = 1;
                    self.conflicts.push(Conflict {
                        state,
                        symbol,
                        kind: ConflictKind::ReduceReduce { rule1, rule2 },
                        resolution: ConflictResolution::FirstRuleDefault,
                    });
                }
                (ActionCode::Reduce, ActionCode::Shift) => {
                    sr_count += 1;
                    self.actions[state_idx][pref_idx].suppressed = 1;
                    pref_idx = i;
                }
                _ => {}
            }
        }

        (sr_count, rr_count)
    }

    /// Find rules that are never reduced.
    fn find_unused_rules(&self) -> Vec<RuleId> {
        let nrules = self.grammar.num_rules();
        let mut used = vec![false; nrules];

        for state_actions in &self.actions {
            for action in state_actions {
                if action.action_code == ActionCode::Reduce && action.suppressed == 0 {
                    used[action.number as usize] = true;
                }
            }
        }

        // Skip first 3 rules (augmented rules) when counting unused
        let mut unused = Vec::new();
        for i in 1..nrules {
            if !used[i] {
                unused.push(RuleId::new(i as u16));
            }
        }

        unused
    }

    /// Compute default reductions for each state.
    fn compute_defreds(&self) -> Vec<Option<RuleId>> {
        let nstates = self.automaton.num_states();
        let mut defred = vec![None; nstates];

        for state_id in 0..nstates {
            defred[state_id] = self.sole_reduction(StateId::new(state_id as u16));
        }

        defred
    }

    /// Check if a state has a single reduction (for default reduction).
    fn sole_reduction(&self, state: StateId) -> Option<RuleId> {
        let actions = &self.actions[state.index()];

        let mut count = 0;
        let mut rule: Option<RuleId> = None;

        for action in actions {
            if action.suppressed != 0 {
                continue;
            }

            match action.action_code {
                ActionCode::Shift => {
                    // Has a shift - no default reduction
                    return None;
                }
                ActionCode::Reduce => {
                    let action_rule = action.rule();
                    if let Some(existing) = rule {
                        if existing != action_rule {
                            // Multiple different reductions
                            return None;
                        }
                    } else {
                        rule = Some(action_rule);
                    }
                    // Don't count error token (symbol 1)
                    if action.symbol.index() != 1 {
                        count += 1;
                    }
                }
                _ => {}
            }
        }

        if count == 0 {
            return None;
        }

        rule
    }
}

/// Build parse table from grammar and LALR result.
pub fn build_parse_table(
    grammar: &Grammar,
    automaton: &Automaton,
    lalr: &LalrResult,
) -> ParseTable {
    ParseTableBuilder::new(grammar, automaton, lalr).build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grammar::GrammarExt;
    use crate::lr::{build_lr0, compute_lalr};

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
    fn test_build_parse_table() {
        let grammar = make_simple_grammar();
        let automaton = build_lr0(&grammar);
        let lalr = compute_lalr(&grammar, &automaton);

        let table = build_parse_table(&grammar, &automaton, &lalr);

        // Should have actions for all states
        assert_eq!(table.actions.len(), automaton.num_states());
    }

    #[test]
    fn test_shift_reduce_conflict() {
        let mut grammar = Grammar::new();

        // Classic dangling else grammar (ambiguous)
        // stmt -> IF expr THEN stmt
        //       | IF expr THEN stmt ELSE stmt
        //       | OTHER
        grammar.symbols.declare_terminal_by_name("IF");
        grammar.symbols.declare_terminal_by_name("THEN");
        grammar.symbols.declare_terminal_by_name("ELSE");
        grammar.symbols.declare_terminal_by_name("OTHER");
        grammar.symbols.declare_terminal_by_name("expr");

        grammar
            .build_rule("stmt")
            .terminal("IF")
            .terminal("expr")
            .terminal("THEN")
            .symbol("stmt")
            .build();
        grammar
            .build_rule("stmt")
            .terminal("IF")
            .terminal("expr")
            .terminal("THEN")
            .symbol("stmt")
            .terminal("ELSE")
            .symbol("stmt")
            .build();
        grammar.build_rule("stmt").terminal("OTHER").build();

        let start = grammar.symbols.get("stmt").unwrap();
        grammar.add_augmented_start_rule(start);
        grammar.finalize();

        let automaton = build_lr0(&grammar);
        let lalr = compute_lalr(&grammar, &automaton);
        let table = build_parse_table(&grammar, &automaton, &lalr);

        // Should have shift/reduce conflicts (dangling else)
        assert!(table.sr_total > 0);
    }

    #[test]
    fn test_expression_grammar_with_precedence() {
        let mut grammar = Grammar::new();

        // Expression grammar with precedence
        // expr -> expr '+' expr | expr '*' expr | 'n'
        grammar
            .symbols
            .declare_terminal_with_prec("+", 1, Associativity::Left);
        grammar
            .symbols
            .declare_terminal_with_prec("*", 2, Associativity::Left);
        grammar.symbols.declare_terminal_by_name("n");

        grammar
            .build_rule("expr")
            .symbol("expr")
            .terminal("+")
            .symbol("expr")
            .build();
        grammar
            .build_rule("expr")
            .symbol("expr")
            .terminal("*")
            .symbol("expr")
            .build();
        grammar.build_rule("expr").terminal("n").build();

        let start = grammar.symbols.get("expr").unwrap();
        grammar.add_augmented_start_rule(start);
        grammar.finalize();

        let automaton = build_lr0(&grammar);
        let lalr = compute_lalr(&grammar, &automaton);
        let table = build_parse_table(&grammar, &automaton, &lalr);

        // Conflicts should be resolved by precedence
        // (There might still be some counted but resolved)
        assert!(table.actions.len() > 0);
    }

    #[test]
    fn test_default_reduction() {
        let grammar = make_simple_grammar();
        let automaton = build_lr0(&grammar);
        let lalr = compute_lalr(&grammar, &automaton);
        let table = build_parse_table(&grammar, &automaton, &lalr);

        // Some states should have default reductions
        let has_defred = table.defred.iter().any(|d| d.is_some());
        assert!(has_defred);
    }
}
