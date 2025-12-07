//! LR state machine types.
//!
//! This module provides types for representing LR(0) items, states,
//! and the state machine (automaton).

use std::fmt;
use std::hash::{Hash, Hasher};

use crate::grammar::{Grammar, RuleId, SymbolId};

/// Unique identifier for a state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StateId(pub u16);

impl StateId {
    /// Create a new state ID.
    #[inline]
    pub fn new(id: u16) -> Self {
        Self(id)
    }

    /// Get the raw index value.
    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Display for StateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "S{}", self.0)
    }
}

impl From<usize> for StateId {
    fn from(id: usize) -> Self {
        Self(id as u16)
    }
}

impl From<StateId> for usize {
    fn from(id: StateId) -> Self {
        id.0 as usize
    }
}

/// An LR(0) item.
///
/// An item represents a position in a production rule, written as:
/// `A -> α . β` where the dot indicates how much of the rule has been seen.
///
/// We represent this compactly as an index into the `ritem` array, where
/// the index points to the symbol after the dot.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Item {
    /// Index into the ritem array (points to symbol after the dot).
    pub ritem_index: u16,
}

impl Item {
    /// Create a new item.
    #[inline]
    pub fn new(ritem_index: u16) -> Self {
        Self { ritem_index }
    }

    /// Get the ritem index.
    #[inline]
    pub fn index(self) -> usize {
        self.ritem_index as usize
    }
}

impl fmt::Debug for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Item({})", self.ritem_index)
    }
}

/// An LR(0) state (also called a "core" in the C code).
///
/// A state consists of a set of kernel items (items with the dot not at
/// the beginning, or the initial item S' -> .S).
#[derive(Debug, Clone)]
pub struct State {
    /// State ID.
    pub id: StateId,

    /// Kernel items (sorted for comparison).
    pub items: Vec<Item>,

    /// The symbol that was shifted to reach this state (None for state 0).
    pub accessing_symbol: Option<SymbolId>,
}

impl State {
    /// Create a new state.
    pub fn new(id: StateId, items: Vec<Item>, accessing_symbol: Option<SymbolId>) -> Self {
        Self {
            id,
            items,
            accessing_symbol,
        }
    }

    /// Get the number of items.
    #[inline]
    pub fn num_items(&self) -> usize {
        self.items.len()
    }
}

impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

impl Eq for State {}

impl Hash for State {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.items.hash(state);
    }
}

/// Shift transitions from a state.
#[derive(Debug, Clone)]
pub struct Shifts {
    /// Source state ID.
    pub state: StateId,

    /// List of (symbol, target_state) pairs.
    pub transitions: Vec<(SymbolId, StateId)>,
}

impl Shifts {
    /// Create new shifts for a state.
    pub fn new(state: StateId) -> Self {
        Self {
            state,
            transitions: Vec::new(),
        }
    }

    /// Add a shift transition.
    pub fn add(&mut self, symbol: SymbolId, target: StateId) {
        self.transitions.push((symbol, target));
    }

    /// Get the number of shifts.
    #[inline]
    pub fn len(&self) -> usize {
        self.transitions.len()
    }

    /// Check if there are no shifts.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.transitions.is_empty()
    }

    /// Get the target state for a symbol.
    pub fn get(&self, symbol: SymbolId) -> Option<StateId> {
        self.transitions
            .iter()
            .find(|(s, _)| *s == symbol)
            .map(|(_, t)| *t)
    }
}

/// Reduce actions for a state.
#[derive(Debug, Clone)]
pub struct Reductions {
    /// Source state ID.
    pub state: StateId,

    /// List of rules that can be reduced in this state.
    pub rules: Vec<RuleId>,
}

impl Reductions {
    /// Create new reductions for a state.
    pub fn new(state: StateId) -> Self {
        Self {
            state,
            rules: Vec::new(),
        }
    }

    /// Add a reduction.
    pub fn add(&mut self, rule: RuleId) {
        self.rules.push(rule);
    }

    /// Get the number of reductions.
    #[inline]
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// Check if there are no reductions.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// The LR(0) automaton.
///
/// This contains all states and their transitions.
#[derive(Debug)]
pub struct Automaton {
    /// All states.
    pub states: Vec<State>,

    /// Shift transitions indexed by state ID.
    pub shifts: Vec<Shifts>,

    /// Reductions indexed by state ID.
    pub reductions: Vec<Reductions>,
}

impl Automaton {
    /// Create a new empty automaton.
    pub fn new() -> Self {
        Self {
            states: Vec::new(),
            shifts: Vec::new(),
            reductions: Vec::new(),
        }
    }

    /// Get the number of states.
    #[inline]
    pub fn num_states(&self) -> usize {
        self.states.len()
    }

    /// Get a state by ID.
    pub fn state(&self, id: StateId) -> &State {
        &self.states[id.index()]
    }

    /// Get shifts for a state.
    pub fn state_shifts(&self, id: StateId) -> &Shifts {
        &self.shifts[id.index()]
    }

    /// Get reductions for a state.
    pub fn state_reductions(&self, id: StateId) -> &Reductions {
        &self.reductions[id.index()]
    }

    /// Print the automaton for debugging.
    pub fn dump(&self, grammar: &Grammar) {
        println!("=== LR(0) Automaton ({} states) ===", self.num_states());

        for state in &self.states {
            println!("\nState {}:", state.id.index());

            // Print accessing symbol
            if let Some(sym) = state.accessing_symbol {
                println!("  (accessed by {})", grammar.symbols.name(sym));
            }

            // Print items
            println!("  Items:");
            for item in &state.items {
                let formatted = format_item(item.index(), grammar);
                println!("    {}", formatted);
            }

            // Print shifts
            let shifts = &self.shifts[state.id.index()];
            if !shifts.is_empty() {
                println!("  Shifts:");
                for (sym, target) in &shifts.transitions {
                    if grammar.symbols.is_terminal(*sym) {
                        println!(
                            "    {} -> State {}",
                            grammar.symbols.name(*sym),
                            target.index()
                        );
                    }
                }
                println!("  Gotos:");
                for (sym, target) in &shifts.transitions {
                    if grammar.symbols.is_non_terminal(*sym) {
                        println!(
                            "    {} -> State {}",
                            grammar.symbols.name(*sym),
                            target.index()
                        );
                    }
                }
            }

            // Print reductions
            let reductions = &self.reductions[state.id.index()];
            if !reductions.is_empty() {
                println!("  Reductions:");
                for &rule_id in &reductions.rules {
                    let rule = grammar.rule(rule_id);
                    println!(
                        "    reduce by rule {}: {}",
                        rule_id.index(),
                        rule.format(&grammar.symbols)
                    );
                }
            }
        }
    }
}

impl Default for Automaton {
    fn default() -> Self {
        Self::new()
    }
}

/// Format an item for display.
///
/// The item is represented as an index into the ritem array.
pub fn format_item(ritem_index: usize, grammar: &Grammar) -> String {
    // Find the rule this item belongs to
    let _ritem = grammar.ritem();
    let rrhs = grammar.rrhs();

    // Find which rule contains this ritem_index
    let mut rule_id = None;
    for (id, _rule) in grammar.iter_rules() {
        let start = rrhs[id.index()];
        let end = rrhs[id.index() + 1];
        if ritem_index >= start && ritem_index <= end {
            rule_id = Some(id);
            break;
        }
    }

    let rule_id = match rule_id {
        Some(id) => id,
        None => return format!("Item({}) - invalid", ritem_index),
    };

    let rule = grammar.rule(rule_id);
    let lhs_name = grammar.symbols.name(rule.lhs);

    // Build the item string
    let mut result = format!("{} :", lhs_name);

    let start = rrhs[rule_id.index()];
    let dot_pos = ritem_index - start;

    for (i, &sym_id) in rule.rhs.iter().enumerate() {
        if i == dot_pos {
            result.push_str(" .");
        }
        result.push(' ');
        result.push_str(grammar.symbols.name(sym_id));
    }

    if dot_pos == rule.rhs.len() {
        result.push_str(" .");
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_state_id() {
        let id = StateId::new(42);
        assert_eq!(id.index(), 42);
        assert_eq!(id.to_string(), "S42");
    }

    #[test]
    fn test_item() {
        let item = Item::new(10);
        assert_eq!(item.index(), 10);
    }

    #[test]
    fn test_state_equality() {
        let s1 = State::new(StateId::new(0), vec![Item::new(1), Item::new(2)], None);
        let s2 = State::new(StateId::new(1), vec![Item::new(1), Item::new(2)], None);
        let s3 = State::new(StateId::new(0), vec![Item::new(1), Item::new(3)], None);

        // States are equal if their items are equal (ignoring ID)
        assert_eq!(s1, s2);
        assert_ne!(s1, s3);
    }

    #[test]
    fn test_shifts() {
        let mut shifts = Shifts::new(StateId::new(0));
        shifts.add(SymbolId::new(3), StateId::new(1));
        shifts.add(SymbolId::new(4), StateId::new(2));

        assert_eq!(shifts.len(), 2);
        assert_eq!(shifts.get(SymbolId::new(3)), Some(StateId::new(1)));
        assert_eq!(shifts.get(SymbolId::new(5)), None);
    }

    #[test]
    fn test_reductions() {
        let mut reds = Reductions::new(StateId::new(0));
        reds.add(RuleId::new(1));
        reds.add(RuleId::new(2));

        assert_eq!(reds.len(), 2);
        assert!(!reds.is_empty());
    }

    #[test]
    fn test_automaton() {
        let mut automaton = Automaton::new();

        let state = State::new(StateId::new(0), vec![Item::new(0)], None);
        automaton.states.push(state);
        automaton.shifts.push(Shifts::new(StateId::new(0)));
        automaton.reductions.push(Reductions::new(StateId::new(0)));

        assert_eq!(automaton.num_states(), 1);
    }
}
