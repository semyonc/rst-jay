//! Grammar rules representation.
//!
//! This module provides types for representing grammar production rules
//! and the complete grammar structure.

use std::fmt;

use super::symbol::{Associativity, SymbolId, SymbolTable};

/// Unique identifier for a grammar rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RuleId(pub u16);

impl RuleId {
    /// Create a new rule ID.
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

impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "R{}", self.0)
    }
}

impl From<usize> for RuleId {
    fn from(id: usize) -> Self {
        Self(id as u16)
    }
}

impl From<RuleId> for usize {
    fn from(id: RuleId) -> Self {
        id.0 as usize
    }
}

/// A grammar production rule.
///
/// Represents a rule of the form: lhs -> rhs[0] rhs[1] ... rhs[n-1] { action }
#[derive(Debug, Clone)]
pub struct Rule {
    /// Left-hand side non-terminal.
    pub lhs: SymbolId,

    /// Right-hand side symbols.
    pub rhs: Vec<SymbolId>,

    /// Precedence level (from %prec or inherited from rightmost terminal).
    pub prec: u16,

    /// Associativity (from %prec or inherited from rightmost terminal).
    pub assoc: Associativity,

    /// Semantic action code (the code inside { ... }).
    pub action: Option<String>,

    /// Line number where the rule was defined.
    pub line: usize,

    /// Line where the semantic action starts (if present).
    pub action_start_line: Option<usize>,

    /// Line where the semantic action ends (if present).
    pub action_end_line: Option<usize>,
}

impl Rule {
    /// Create a new rule.
    pub fn new(lhs: SymbolId, rhs: Vec<SymbolId>) -> Self {
        Self {
            lhs,
            rhs,
            prec: 0,
            assoc: Associativity::None,
            action: None,
            line: 0,
            action_start_line: None,
            action_end_line: None,
        }
    }

    /// Set the semantic action.
    pub fn with_action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }

    /// Set the precedence and associativity.
    pub fn with_prec(mut self, prec: u16, assoc: Associativity) -> Self {
        self.prec = prec;
        self.assoc = assoc;
        self
    }

    /// Set the line number.
    pub fn with_line(mut self, line: usize) -> Self {
        self.line = line;
        self
    }

    /// Get the length of the right-hand side.
    #[inline]
    pub fn rhs_len(&self) -> usize {
        self.rhs.len()
    }

    /// Check if this is an empty (epsilon) production.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.rhs.is_empty()
    }

    /// Format the rule for display.
    pub fn format(&self, symbols: &SymbolTable) -> String {
        let lhs_name = symbols.name(self.lhs);
        if self.rhs.is_empty() {
            format!("{} : /* empty */", lhs_name)
        } else {
            let rhs_names: Vec<_> = self.rhs.iter().map(|&id| symbols.name(id)).collect();
            format!("{} : {}", lhs_name, rhs_names.join(" "))
        }
    }
}

/// The complete grammar.
///
/// Contains the symbol table, all production rules, and metadata.
#[derive(Debug)]
pub struct Grammar {
    /// Symbol table.
    pub symbols: SymbolTable,

    /// All production rules.
    pub rules: Vec<Rule>,

    /// Prolog code (from %{ ... %}).
    pub prolog: String,

    /// Line where the prolog block starts.
    pub prolog_line: Option<usize>,

    /// Local declarations (from %{ ... %} inside class).
    pub local: String,

    /// Line where the local declarations start.
    pub local_line: Option<usize>,

    /// Epilog code (after the second %%).
    pub epilog: String,

    /// Union/type declarations.
    pub union_code: Option<String>,

    /// Expected number of shift/reduce conflicts (%expect).
    pub expected_conflicts: Option<usize>,
}

impl Grammar {
    /// Create a new empty grammar.
    pub fn new() -> Self {
        Self {
            symbols: SymbolTable::new(),
            rules: Vec::new(),
            prolog: String::new(),
            prolog_line: None,
            local: String::new(),
            local_line: None,
            epilog: String::new(),
            union_code: None,
            expected_conflicts: None,
        }
    }

    /// Add a rule to the grammar.
    pub fn add_rule(&mut self, rule: Rule) -> RuleId {
        let id = RuleId::new(self.rules.len() as u16);
        self.rules.push(rule);
        id
    }

    /// Get a rule by ID.
    pub fn rule(&self, id: RuleId) -> &Rule {
        &self.rules[id.index()]
    }

    /// Get a mutable reference to a rule by ID.
    pub fn rule_mut(&mut self, id: RuleId) -> &mut Rule {
        &mut self.rules[id.index()]
    }

    /// Get the number of rules.
    pub fn num_rules(&self) -> usize {
        self.rules.len()
    }

    /// Iterate over all rules with their IDs.
    pub fn iter_rules(&self) -> impl Iterator<Item = (RuleId, &Rule)> {
        self.rules
            .iter()
            .enumerate()
            .map(|(i, r)| (RuleId::new(i as u16), r))
    }

    /// Get rules for a specific non-terminal.
    pub fn rules_for(&self, lhs: SymbolId) -> impl Iterator<Item = (RuleId, &Rule)> {
        self.iter_rules().filter(move |(_, r)| r.lhs == lhs)
    }

    /// Add the augmented start rule ($accept -> start_symbol $end).
    ///
    /// This should be called after all user rules have been added.
    pub fn add_augmented_start_rule(&mut self, start_symbol: SymbolId) {
        use super::symbol::well_known;

        // Create the augmented rule: $accept -> start_symbol $end
        let rule = Rule::new(well_known::ACCEPT, vec![start_symbol, well_known::END]);

        // Insert at the beginning (rule 0)
        self.rules.insert(0, rule);

        // Set the start symbol in the symbol table
        self.symbols.start_symbol = Some(start_symbol);
    }

    /// Finalize the grammar after parsing.
    ///
    /// This finalizes the symbol table and performs validation.
    pub fn finalize(&mut self) {
        // Finalize symbols and get the remapping
        let remap = self.symbols.finalize();

        // Remap all symbol IDs in rules
        for rule in &mut self.rules {
            rule.lhs = remap[rule.lhs.index()];
            for sym in &mut rule.rhs {
                *sym = remap[sym.index()];
            }
        }

        // Inherit precedence from rightmost terminal for rules without explicit %prec
        for rule in &mut self.rules {
            if rule.prec == 0 {
                // Find rightmost terminal in RHS
                for &sym_id in rule.rhs.iter().rev() {
                    if self.symbols.is_terminal(sym_id) {
                        let sym = self.symbols.symbol(sym_id);
                        if sym.prec > 0 {
                            rule.prec = sym.prec;
                            rule.assoc = sym.assoc;
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Get the start symbol.
    pub fn start_symbol(&self) -> Option<SymbolId> {
        self.symbols.start_symbol
    }

    /// Get the number of terminal symbols.
    pub fn num_terminals(&self) -> usize {
        self.symbols.num_terminals()
    }

    /// Get the number of non-terminal symbols.
    pub fn num_non_terminals(&self) -> usize {
        self.symbols.num_non_terminals()
    }

    /// Get the total number of symbols.
    pub fn num_symbols(&self) -> usize {
        self.symbols.len()
    }

    /// Print the grammar for debugging.
    pub fn dump(&self) {
        println!("=== Grammar ===");
        println!("Terminals ({}):", self.num_terminals());
        for (id, sym) in self.symbols.terminals() {
            println!(
                "  {:3}: {} (value={:?}, prec={}, assoc={})",
                id.index(),
                sym.name,
                sym.value,
                sym.prec,
                sym.assoc
            );
        }

        println!("\nNon-terminals ({}):", self.num_non_terminals());
        for (id, sym) in self.symbols.non_terminals() {
            println!("  {:3}: {}", id.index(), sym.name);
        }

        println!("\nRules ({}):", self.num_rules());
        for (id, rule) in self.iter_rules() {
            println!("  {:3}: {}", id.index(), rule.format(&self.symbols));
        }
    }
}

impl Default for Grammar {
    fn default() -> Self {
        Self::new()
    }
}

/// Builder for constructing rules with named symbol references.
///
/// This provides a convenient way to build rules for testing.
pub struct RuleBuilder<'a> {
    grammar: &'a mut Grammar,
    lhs: SymbolId,
    rhs: Vec<SymbolId>,
    prec: u16,
    assoc: Associativity,
    action: Option<String>,
}

impl<'a> RuleBuilder<'a> {
    /// Create a new rule builder.
    pub fn new(grammar: &'a mut Grammar, lhs_name: &str) -> Self {
        let lhs = grammar.symbols.lookup(lhs_name);
        grammar.symbols.declare_non_terminal(lhs);
        Self {
            grammar,
            lhs,
            rhs: Vec::new(),
            prec: 0,
            assoc: Associativity::None,
            action: None,
        }
    }

    /// Add a symbol to the right-hand side by name.
    pub fn symbol(mut self, name: &str) -> Self {
        let id = self.grammar.symbols.lookup(name);
        self.rhs.push(id);
        self
    }

    /// Add a terminal symbol to the right-hand side.
    pub fn terminal(mut self, name: &str) -> Self {
        let id = self.grammar.symbols.lookup(name);
        self.grammar.symbols.declare_terminal(id);
        self.rhs.push(id);
        self
    }

    /// Add a literal character to the right-hand side.
    pub fn literal(mut self, ch: char) -> Self {
        let id = self.grammar.symbols.lookup_literal(ch);
        self.rhs.push(id);
        self
    }

    /// Set the precedence.
    pub fn prec(mut self, prec: u16, assoc: Associativity) -> Self {
        self.prec = prec;
        self.assoc = assoc;
        self
    }

    /// Set the action.
    pub fn action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }

    /// Build and add the rule to the grammar.
    pub fn build(self) -> RuleId {
        let rule = Rule {
            lhs: self.lhs,
            rhs: self.rhs,
            prec: self.prec,
            assoc: self.assoc,
            action: self.action,
            line: 0,
            action_start_line: None,
            action_end_line: None,
        };
        self.grammar.add_rule(rule)
    }
}

/// Extension trait for Grammar to enable builder pattern.
pub trait GrammarExt {
    fn build_rule(&mut self, lhs: &str) -> RuleBuilder<'_>;
}

impl GrammarExt for Grammar {
    fn build_rule(&mut self, lhs: &str) -> RuleBuilder<'_> {
        RuleBuilder::new(self, lhs)
    }
}

#[cfg(test)]
mod tests {
    use super::GrammarExt;
    use super::*;

    #[test]
    fn test_rule_id() {
        let id = RuleId::new(5);
        assert_eq!(id.index(), 5);
        assert_eq!(id.to_string(), "R5");
    }

    #[test]
    fn test_rule_creation() {
        let rule = Rule::new(SymbolId::new(3), vec![SymbolId::new(4), SymbolId::new(5)]);
        assert_eq!(rule.lhs, SymbolId::new(3));
        assert_eq!(rule.rhs.len(), 2);
        assert!(!rule.is_empty());
    }

    #[test]
    fn test_empty_rule() {
        let rule = Rule::new(SymbolId::new(3), vec![]);
        assert!(rule.is_empty());
        assert_eq!(rule.rhs_len(), 0);
    }

    #[test]
    fn test_grammar_new() {
        let grammar = Grammar::new();
        assert_eq!(grammar.num_rules(), 0);
        assert!(grammar.prolog.is_empty());
    }

    #[test]
    fn test_grammar_add_rule() {
        let mut grammar = Grammar::new();

        let lhs = grammar.symbols.lookup("expr");
        let term = grammar.symbols.lookup("term");

        let rule = Rule::new(lhs, vec![term]);
        let id = grammar.add_rule(rule);

        assert_eq!(id, RuleId::new(0));
        assert_eq!(grammar.num_rules(), 1);
    }

    #[test]
    fn test_rule_builder() {
        let mut grammar = Grammar::new();

        // Build: expr -> expr '+' term
        let rule_id = grammar
            .build_rule("expr")
            .symbol("expr")
            .literal('+')
            .symbol("term")
            .action("$$ = $1 + $3;")
            .build();

        let rule = grammar.rule(rule_id);
        assert_eq!(rule.rhs.len(), 3);
        assert!(rule.action.is_some());
    }

    #[test]
    fn test_grammar_rules_for() {
        let mut grammar = Grammar::new();

        // expr -> expr '+' term
        grammar
            .build_rule("expr")
            .symbol("expr")
            .literal('+')
            .symbol("term")
            .build();

        // expr -> term
        grammar.build_rule("expr").symbol("term").build();

        // term -> NUMBER
        grammar.build_rule("term").terminal("NUMBER").build();

        let expr_id = grammar.symbols.get("expr").unwrap();
        let expr_rules: Vec<_> = grammar.rules_for(expr_id).collect();
        assert_eq!(expr_rules.len(), 2);
    }

    #[test]
    fn test_rule_format() {
        let mut grammar = Grammar::new();

        grammar
            .build_rule("expr")
            .symbol("expr")
            .literal('+')
            .symbol("term")
            .build();

        let rule = &grammar.rules[0];
        let formatted = rule.format(&grammar.symbols);
        assert!(formatted.contains("expr"));
        assert!(formatted.contains("'+'"));
        assert!(formatted.contains("term"));
    }

    #[test]
    fn test_augmented_start_rule() {
        let mut grammar = Grammar::new();

        grammar.build_rule("program").terminal("STMT").build();

        let start = grammar.symbols.get("program").unwrap();
        grammar.add_augmented_start_rule(start);

        assert_eq!(grammar.num_rules(), 2);
        // Augmented rule should be at index 0
        let aug_rule = &grammar.rules[0];
        assert_eq!(aug_rule.lhs, super::super::symbol::well_known::ACCEPT);
    }
}
