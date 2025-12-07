//! LALR(1) lookahead computation.
//!
//! This module computes LALR(1) lookahead sets for the LR(0) automaton.
//! The algorithm follows DeRemer and Pennello's approach using the
//! digraph algorithm for efficient computation of FOLLOW sets.

use crate::grammar::{Grammar, GrammarAnalysis, RuleId, SymbolId};
use crate::BitSet;

use super::state::{Automaton, StateId};

/// Index into the goto transitions array.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GotoId(pub u16);

impl GotoId {
    #[inline]
    pub fn new(id: u16) -> Self {
        Self(id)
    }

    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// Lookahead sets for LALR parsing.
///
/// For each reduction in each state, this stores the set of terminals
/// that can follow the reduction (the lookahead set).
#[derive(Debug)]
pub struct Lookaheads {
    /// For each state, the starting index in the lookahead arrays.
    /// `lookaheads[state]` gives the first index for state's reductions.
    /// `lookaheads[nstates]` gives the total count.
    lookahead_start: Vec<usize>,

    /// The rule being reduced for each lookahead entry.
    la_rules: Vec<RuleId>,

    /// Lookahead sets indexed by the combined (state, reduction) index.
    /// Each entry is a BitSet of terminal symbols.
    la_sets: Vec<BitSet>,

    /// Number of terminals (for future use in table generation).
    #[allow(dead_code)]
    ntokens: usize,
}

impl Lookaheads {
    /// Create an empty lookaheads structure (for testing).
    pub fn empty() -> Self {
        Self {
            lookahead_start: vec![0],
            la_rules: Vec::new(),
            la_sets: Vec::new(),
            ntokens: 0,
        }
    }

    /// Get the range of lookahead indices for a state.
    pub fn state_range(&self, state: StateId) -> std::ops::Range<usize> {
        let start = self.lookahead_start[state.index()];
        let end = self.lookahead_start[state.index() + 1];
        start..end
    }

    /// Get the rule for a lookahead entry.
    pub fn rule(&self, index: usize) -> RuleId {
        self.la_rules[index]
    }

    /// Get the lookahead set for an entry.
    pub fn lookahead_set(&self, index: usize) -> &BitSet {
        &self.la_sets[index]
    }

    /// Check if a terminal is in the lookahead set.
    pub fn contains(&self, index: usize, terminal: SymbolId) -> bool {
        self.la_sets[index].contains(terminal.index())
    }

    /// Get all lookaheads for a state as (rule, lookahead_set) pairs.
    pub fn state_lookaheads(&self, state: StateId) -> impl Iterator<Item = (RuleId, &BitSet)> {
        let range = self.state_range(state);
        self.la_rules[range.clone()]
            .iter()
            .copied()
            .zip(self.la_sets[range].iter())
    }

    /// Total number of lookahead entries.
    pub fn len(&self) -> usize {
        self.la_rules.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.la_rules.is_empty()
    }
}

/// Goto map for mapping (state, symbol) pairs to goto indices.
///
/// This enables efficient lookup of goto transitions and is used
/// for building the includes and lookback relations.
#[derive(Debug)]
pub struct GotoMap {
    /// For each non-terminal symbol, the starting index in the goto arrays.
    /// Indexed by (symbol - ntokens).
    symbol_start: Vec<usize>,

    /// Source states for each goto transition.
    from_state: Vec<StateId>,

    /// Target states for each goto transition.
    to_state: Vec<StateId>,

    /// Number of terminals.
    ntokens: usize,
}

impl GotoMap {
    /// Create an empty goto map (for testing).
    pub fn empty() -> Self {
        Self {
            symbol_start: vec![0],
            from_state: Vec::new(),
            to_state: Vec::new(),
            ntokens: 0,
        }
    }

    /// Get the number of goto transitions.
    pub fn num_gotos(&self) -> usize {
        self.from_state.len()
    }

    /// Map a (state, symbol) pair to a goto index.
    pub fn map_goto(&self, state: StateId, symbol: SymbolId) -> Option<GotoId> {
        let var_index = symbol.index().checked_sub(self.ntokens)?;
        if var_index >= self.symbol_start.len() - 1 {
            return None;
        }

        let start = self.symbol_start[var_index];
        let end = self.symbol_start[var_index + 1];

        // Binary search for the state
        let slice = &self.from_state[start..end];
        match slice.binary_search_by_key(&state.index(), |s| s.index()) {
            Ok(pos) => Some(GotoId::new((start + pos) as u16)),
            Err(_) => None,
        }
    }

    /// Get the source state for a goto transition.
    pub fn from_state(&self, id: GotoId) -> StateId {
        self.from_state[id.index()]
    }

    /// Get the target state for a goto transition.
    pub fn to_state(&self, id: GotoId) -> StateId {
        self.to_state[id.index()]
    }

    /// Get the start/end offsets for a non-terminal's goto entries
    /// (indexes into the from_state/to_state arrays).
    pub fn range_for_var(&self, var_index: usize) -> (usize, usize) {
        let start = self.symbol_start.get(var_index).copied().unwrap_or(0);
        let end = self
            .symbol_start
            .get(var_index + 1)
            .copied()
            .unwrap_or(start);
        (start, end)
    }

    /// Get the source state at a raw goto array index.
    pub fn from_state_at(&self, idx: usize) -> StateId {
        self.from_state[idx]
    }

    /// Get the target state at a raw goto array index.
    pub fn to_state_at(&self, idx: usize) -> StateId {
        self.to_state[idx]
    }
}

/// LALR(1) computation result.
#[derive(Debug)]
pub struct LalrResult {
    /// Computed lookahead sets.
    pub lookaheads: Lookaheads,

    /// Goto transition map.
    pub goto_map: GotoMap,
}

/// Builder for LALR(1) lookahead sets.
pub struct LalrBuilder<'a> {
    grammar: &'a Grammar,
    automaton: &'a Automaton,
    analysis: GrammarAnalysis,

    /// Number of tokens.
    ntokens: usize,

    /// Number of non-terminal symbols.
    nvars: usize,

    /// Maximum RHS length.
    maxrhs: usize,

    /// Goto map.
    goto_map: GotoMap,

    /// F array: FIRST sets for goto transitions (used in digraph).
    /// Indexed by goto_id * ntokens + terminal.
    f_sets: Vec<BitSet>,

    /// Includes relation: includes[i] = list of goto indices that i includes.
    includes: Vec<Vec<GotoId>>,

    /// Lookback relation: lookback[la_index] = list of goto indices.
    lookback: Vec<Vec<GotoId>>,

    /// Lookahead start indices for each state.
    lookahead_start: Vec<usize>,

    /// Rules for each lookahead entry.
    la_rules: Vec<RuleId>,

    /// Lookahead sets.
    la_sets: Vec<BitSet>,
}

impl<'a> LalrBuilder<'a> {
    /// Create a new LALR builder.
    pub fn new(grammar: &'a Grammar, automaton: &'a Automaton) -> Self {
        let ntokens = grammar.num_terminals();
        let nvars = grammar.num_non_terminals();
        let analysis = GrammarAnalysis::new(grammar);

        Self {
            grammar,
            automaton,
            analysis,
            ntokens,
            nvars,
            maxrhs: 0,
            goto_map: GotoMap {
                symbol_start: Vec::new(),
                from_state: Vec::new(),
                to_state: Vec::new(),
                ntokens,
            },
            f_sets: Vec::new(),
            includes: Vec::new(),
            lookback: Vec::new(),
            lookahead_start: Vec::new(),
            la_rules: Vec::new(),
            la_sets: Vec::new(),
        }
    }

    /// Build LALR lookaheads.
    pub fn build(mut self) -> LalrResult {
        self.set_maxrhs();
        self.initialize_la();
        self.set_goto_map();
        self.initialize_f();
        self.build_relations();
        self.compute_follows();
        self.compute_lookaheads();

        LalrResult {
            lookaheads: Lookaheads {
                lookahead_start: self.lookahead_start,
                la_rules: self.la_rules,
                la_sets: self.la_sets,
                ntokens: self.ntokens,
            },
            goto_map: self.goto_map,
        }
    }

    /// Compute maximum RHS length.
    fn set_maxrhs(&mut self) {
        self.maxrhs = self
            .grammar
            .iter_rules()
            .map(|(_, rule)| rule.rhs.len())
            .max()
            .unwrap_or(0);
    }

    /// Initialize lookahead arrays.
    fn initialize_la(&mut self) {
        let nstates = self.automaton.num_states();

        // Count reductions per state
        self.lookahead_start = Vec::with_capacity(nstates + 1);
        let mut total = 0;

        for i in 0..nstates {
            self.lookahead_start.push(total);
            total += self.automaton.reductions[i].rules.len();
        }
        self.lookahead_start.push(total);

        // Initialize arrays
        self.la_sets = vec![BitSet::new(self.ntokens); total];
        self.la_rules = Vec::with_capacity(total);
        self.lookback = vec![Vec::new(); total];

        // Fill in rule numbers
        for i in 0..nstates {
            for &rule_id in &self.automaton.reductions[i].rules {
                self.la_rules.push(rule_id);
            }
        }
    }

    /// Build the goto map from shift transitions.
    fn set_goto_map(&mut self) {
        // Count gotos per symbol
        let mut goto_count = vec![0usize; self.nvars + 1];

        for shifts in &self.automaton.shifts {
            for &(symbol, _target) in &shifts.transitions {
                let sym_index = symbol.index();
                if sym_index >= self.ntokens {
                    // Non-terminal transition (goto)
                    let var_index = sym_index - self.ntokens;
                    goto_count[var_index] += 1;
                }
            }
        }

        // Compute start indices
        self.goto_map.symbol_start = Vec::with_capacity(self.nvars + 1);
        let mut total = 0;
        for &count in &goto_count[..self.nvars] {
            self.goto_map.symbol_start.push(total);
            total += count;
        }
        self.goto_map.symbol_start.push(total);

        let ngotos = total;

        // Fill in from/to states
        self.goto_map.from_state = vec![StateId::new(0); ngotos];
        self.goto_map.to_state = vec![StateId::new(0); ngotos];

        // Temporary indices for filling
        let mut temp_idx = self.goto_map.symbol_start.clone();

        for shifts in &self.automaton.shifts {
            for &(symbol, target) in &shifts.transitions {
                let sym_index = symbol.index();
                if sym_index >= self.ntokens {
                    let var_index = sym_index - self.ntokens;
                    let idx = temp_idx[var_index];
                    temp_idx[var_index] += 1;

                    self.goto_map.from_state[idx] = shifts.state;
                    self.goto_map.to_state[idx] = target;
                }
            }
        }

        // Sort each symbol's gotos by from_state for binary search
        for var_index in 0..self.nvars {
            let start = self.goto_map.symbol_start[var_index];
            let end = self.goto_map.symbol_start[var_index + 1];

            // Create pairs, sort, and unpack
            let mut pairs: Vec<_> = (start..end)
                .map(|i| (self.goto_map.from_state[i], self.goto_map.to_state[i]))
                .collect();
            pairs.sort_by_key(|(from, _)| from.index());

            for (i, (from, to)) in pairs.into_iter().enumerate() {
                self.goto_map.from_state[start + i] = from;
                self.goto_map.to_state[start + i] = to;
            }
        }
    }

    /// Initialize F (FIRST sets for reads relation).
    fn initialize_f(&mut self) {
        let ngotos = self.goto_map.num_gotos();
        self.f_sets = vec![BitSet::new(self.ntokens); ngotos];

        // Reads relation for digraph
        let mut reads: Vec<Vec<GotoId>> = vec![Vec::new(); ngotos];

        for goto_id in 0..ngotos {
            let target_state = self.goto_map.to_state[goto_id];
            let shifts = &self.automaton.shifts[target_state.index()];

            for &(symbol, _shift_target) in &shifts.transitions {
                if symbol.index() < self.ntokens {
                    // Terminal: add to FIRST set
                    self.f_sets[goto_id].insert(symbol.index());
                } else {
                    // Non-terminal: if nullable, add to reads relation
                    if self.analysis.nullable[symbol.index()] {
                        if let Some(edge) = self.goto_map.map_goto(target_state, symbol) {
                            reads[goto_id].push(edge);
                        }
                    }
                }
            }
        }

        // Add $end to F[0] (the initial state's goto)
        if !self.f_sets.is_empty() {
            self.f_sets[0].insert(0); // $end is symbol 0
        }

        // Apply digraph algorithm to propagate through reads relation
        let mut f_sets = std::mem::take(&mut self.f_sets);
        self.digraph(&reads, &mut f_sets);
        self.f_sets = f_sets;
    }

    /// Build includes and lookback relations.
    fn build_relations(&mut self) {
        let ngotos = self.goto_map.num_gotos();
        self.includes = vec![Vec::new(); ngotos];

        // Clone data needed for iteration to avoid borrow conflicts
        let derives = self.analysis.derives.clone();
        let ritem = self.analysis.ritem.clone();
        let rrhs = self.analysis.rrhs.clone();
        let nullable = self.analysis.nullable.clone();

        // Temporary states array for path tracking
        let mut states = vec![StateId::new(0); self.maxrhs + 1];

        for goto_id in 0..ngotos {
            let state1 = self.goto_map.from_state[goto_id];
            let target_state = self.goto_map.to_state[goto_id];
            let symbol1 = self.accessing_symbol(target_state);

            // Skip if no accessing symbol (shouldn't happen for gotos)
            let symbol1 = match symbol1 {
                Some(s) => s,
                None => continue,
            };

            // For each rule that derives from symbol1 (skip terminals)
            if symbol1.index() < self.ntokens {
                continue;
            }

            for &rule_id in &derives[symbol1.index()] {
                let rule_idx = rule_id.index();

                // Trace path through states
                states[0] = state1;
                let mut stateno = state1;
                let mut length = 1;

                // Walk through RHS symbols
                let rhs_start = rrhs[rule_idx];
                let rhs_end = rrhs[rule_idx + 1];

                for i in rhs_start..rhs_end {
                    let sym = ritem[i];
                    if sym < 0 {
                        break; // End marker
                    }
                    let symbol2 = SymbolId::new(sym as u16);

                    // Find transition for symbol2
                    if let Some(next_state) = self.find_shift(stateno, symbol2) {
                        stateno = next_state;
                        states[length] = stateno;
                        length += 1;
                    }
                }

                // Add lookback edge
                self.add_lookback_edge(stateno, rule_id, GotoId::new(goto_id as u16));

                // Build includes relation by walking back through nullable suffix
                // Match C code: length-- before loop, then --length before using states[length]
                length -= 1;

                // Walk backwards through RHS, starting from the last symbol
                // rp starts pointing past the end marker, we decrement in the loop
                let mut rp = rhs_end;

                loop {
                    if rp <= rhs_start {
                        break;
                    }
                    rp -= 1;
                    let sym = ritem[rp];
                    if sym < 0 {
                        // Skip end marker
                        continue;
                    }
                    let symbol = SymbolId::new(sym as u16);

                    if symbol.index() >= self.ntokens {
                        // Non-terminal: use states[--length] like C code
                        if length == 0 {
                            break;
                        }
                        length -= 1;
                        let from_state = states[length];
                        if let Some(edge) = self.goto_map.map_goto(from_state, symbol) {
                            self.includes[goto_id].push(edge);
                        }

                        // Continue only if nullable and we have more states
                        if !nullable[symbol.index()] || length == 0 {
                            break;
                        }
                    } else {
                        // Terminal - stop
                        break;
                    }
                }
            }
        }

        // Transpose includes relation
        self.includes = self.transpose(&self.includes);
    }

    /// Get the accessing symbol for a state.
    fn accessing_symbol(&self, state: StateId) -> Option<SymbolId> {
        self.automaton.states[state.index()].accessing_symbol
    }

    /// Find shift/goto transition.
    fn find_shift(&self, state: StateId, symbol: SymbolId) -> Option<StateId> {
        self.automaton.shifts[state.index()]
            .transitions
            .iter()
            .find(|(s, _)| *s == symbol)
            .map(|(_, t)| *t)
    }

    /// Add a lookback edge.
    fn add_lookback_edge(&mut self, state: StateId, rule: RuleId, goto: GotoId) {
        let start = self.lookahead_start[state.index()];
        let end = self.lookahead_start[state.index() + 1];

        for i in start..end {
            if self.la_rules[i] == rule {
                self.lookback[i].push(goto);
                return;
            }
        }
    }

    /// Transpose a relation.
    fn transpose(&self, relation: &[Vec<GotoId>]) -> Vec<Vec<GotoId>> {
        let n = relation.len();

        // Count incoming edges
        let mut counts = vec![0usize; n];
        for edges in relation {
            for &target in edges {
                counts[target.index()] += 1;
            }
        }

        // Build transposed relation
        let mut transposed: Vec<Vec<GotoId>> =
            counts.iter().map(|&c| Vec::with_capacity(c)).collect();

        for (i, edges) in relation.iter().enumerate() {
            for &target in edges {
                transposed[target.index()].push(GotoId::new(i as u16));
            }
        }

        transposed
    }

    /// Compute FOLLOWS using digraph algorithm on includes relation.
    fn compute_follows(&mut self) {
        let mut f_sets = std::mem::take(&mut self.f_sets);
        self.digraph(&self.includes, &mut f_sets);
        self.f_sets = f_sets;
    }

    /// Compute final lookahead sets from lookback and F.
    fn compute_lookaheads(&mut self) {
        let n = self.la_rules.len();

        for i in 0..n {
            for &goto in &self.lookback[i] {
                self.la_sets[i].union_with(&self.f_sets[goto.index()]);
            }
        }
    }

    /// Digraph algorithm for transitive closure of set-valued relations.
    ///
    /// This computes the transitive closure of the relation and propagates
    /// the sets. Uses Tarjan's algorithm for SCCs.
    fn digraph(&self, relation: &[Vec<GotoId>], sets: &mut [BitSet]) {
        let n = relation.len();
        if n == 0 {
            return;
        }

        let infinity = n + 2;
        let mut index = vec![0usize; n];
        let mut stack = Vec::with_capacity(n);

        for i in 0..n {
            if index[i] == 0 && !relation[i].is_empty() {
                self.traverse(i, relation, sets, &mut index, &mut stack, infinity);
            }
        }
    }

    /// Traverse for digraph algorithm (Tarjan's SCC).
    fn traverse(
        &self,
        i: usize,
        relation: &[Vec<GotoId>],
        sets: &mut [BitSet],
        index: &mut [usize],
        stack: &mut Vec<usize>,
        infinity: usize,
    ) {
        stack.push(i);
        let height = stack.len();
        index[i] = height;

        for &edge in &relation[i] {
            let j = edge.index();

            if index[j] == 0 {
                self.traverse(j, relation, sets, index, stack, infinity);
            }

            if index[i] > index[j] {
                index[i] = index[j];
            }

            // Union sets
            let j_set = sets[j].clone();
            sets[i].union_with(&j_set);
        }

        if index[i] == height {
            // Found an SCC root
            loop {
                let j = stack.pop().unwrap();
                index[j] = infinity;

                if i == j {
                    break;
                }

                // Copy set from root to all SCC members
                sets[j] = sets[i].clone();
            }
        }
    }
}

/// Compute LALR(1) lookaheads for an automaton.
pub fn compute_lalr(grammar: &Grammar, automaton: &Automaton) -> LalrResult {
    LalrBuilder::new(grammar, automaton).build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grammar::GrammarExt;
    use crate::lr::build_lr0;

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
    fn test_compute_lalr() {
        let grammar = make_simple_grammar();
        let automaton = build_lr0(&grammar);

        let result = compute_lalr(&grammar, &automaton);

        // Should have computed lookaheads
        assert!(!result.lookaheads.is_empty());
    }

    #[test]
    fn test_goto_map() {
        let grammar = make_simple_grammar();
        let automaton = build_lr0(&grammar);

        let result = compute_lalr(&grammar, &automaton);

        // Should have some gotos
        assert!(result.goto_map.num_gotos() > 0);
    }

    #[test]
    fn test_lookahead_sets() {
        let grammar = make_simple_grammar();
        let automaton = build_lr0(&grammar);

        let result = compute_lalr(&grammar, &automaton);

        // Check that lookahead sets are non-empty for states with reductions
        for state_id in 0..automaton.num_states() {
            let state = StateId::new(state_id as u16);
            let reductions = &automaton.reductions[state_id];

            if !reductions.is_empty() {
                // This state has reductions, so it should have lookaheads
                let range = result.lookaheads.state_range(state);
                assert!(!range.is_empty());
            }
        }
    }

    #[test]
    fn test_expression_grammar_lalr() {
        let mut grammar = Grammar::new();

        // expr -> expr '+' term | term
        // term -> term '*' factor | factor
        // factor -> '(' expr ')' | 'n'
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
        grammar.build_rule("factor").literal('n').build();

        let start = grammar.symbols.get("expr").unwrap();
        grammar.add_augmented_start_rule(start);
        grammar.finalize();

        let automaton = build_lr0(&grammar);
        let result = compute_lalr(&grammar, &automaton);

        // Expression grammar should produce valid lookaheads
        assert!(result.lookaheads.len() > 0);
        assert!(result.goto_map.num_gotos() > 0);
    }
}
