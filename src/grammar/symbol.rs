//! Symbol table for grammar symbols.
//!
//! This module provides types for representing grammar symbols (terminals and
//! non-terminals) and a symbol table for efficient lookup.

use std::collections::HashMap;
use std::fmt;

/// Unique identifier for a symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SymbolId(pub u16);

impl SymbolId {
    /// Create a new symbol ID.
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

impl fmt::Display for SymbolId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "S{}", self.0)
    }
}

impl From<usize> for SymbolId {
    fn from(id: usize) -> Self {
        Self(id as u16)
    }
}

impl From<SymbolId> for usize {
    fn from(id: SymbolId) -> Self {
        id.0 as usize
    }
}

/// Classification of a symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SymbolClass {
    /// Classification not yet determined.
    #[default]
    Unknown,
    /// Terminal symbol (token).
    Terminal,
    /// Non-terminal symbol.
    NonTerminal,
}

impl fmt::Display for SymbolClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SymbolClass::Unknown => write!(f, "unknown"),
            SymbolClass::Terminal => write!(f, "terminal"),
            SymbolClass::NonTerminal => write!(f, "non-terminal"),
        }
    }
}

/// Associativity of an operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Associativity {
    /// No associativity specified (default for tokens).
    #[default]
    None,
    /// Left-associative (%left).
    Left,
    /// Right-associative (%right).
    Right,
    /// Non-associative (%nonassoc).
    NonAssoc,
}

impl fmt::Display for Associativity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Associativity::None => write!(f, "none"),
            Associativity::Left => write!(f, "left"),
            Associativity::Right => write!(f, "right"),
            Associativity::NonAssoc => write!(f, "nonassoc"),
        }
    }
}

/// A grammar symbol (terminal or non-terminal).
#[derive(Debug, Clone)]
pub struct Symbol {
    /// Symbol name.
    pub name: String,

    /// Type tag for semantic values (from %type or <tag>).
    pub tag: Option<String>,

    /// Token value (for terminals).
    pub value: Option<i16>,

    /// Symbol classification.
    pub class: SymbolClass,

    /// Precedence level (0 = none).
    pub prec: u16,

    /// Associativity.
    pub assoc: Associativity,
}

impl Symbol {
    /// Create a new symbol with the given name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            tag: None,
            value: None,
            class: SymbolClass::Unknown,
            prec: 0,
            assoc: Associativity::None,
        }
    }

    /// Create a terminal symbol.
    pub fn terminal(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            tag: None,
            value: None,
            class: SymbolClass::Terminal,
            prec: 0,
            assoc: Associativity::None,
        }
    }

    /// Create a non-terminal symbol.
    pub fn non_terminal(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            tag: None,
            value: None,
            class: SymbolClass::NonTerminal,
            prec: 0,
            assoc: Associativity::None,
        }
    }

    /// Check if this is a terminal symbol.
    #[inline]
    pub fn is_terminal(&self) -> bool {
        self.class == SymbolClass::Terminal
    }

    /// Check if this is a non-terminal symbol.
    #[inline]
    pub fn is_non_terminal(&self) -> bool {
        self.class == SymbolClass::NonTerminal
    }

    /// Set the type tag.
    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    /// Set the token value.
    pub fn with_value(mut self, value: i16) -> Self {
        self.value = Some(value);
        self
    }

    /// Set precedence and associativity.
    pub fn with_prec(mut self, prec: u16, assoc: Associativity) -> Self {
        self.prec = prec;
        self.assoc = assoc;
        self
    }
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}

/// Well-known symbol indices.
pub mod well_known {
    use super::SymbolId;

    /// The end-of-input marker ($end).
    pub const END: SymbolId = SymbolId(0);

    /// The error token.
    pub const ERROR: SymbolId = SymbolId(1);

    /// The augmented start symbol ($accept).
    pub const ACCEPT: SymbolId = SymbolId(2);
}

/// Symbol table for grammar symbols.
///
/// The symbol table stores all symbols and provides efficient name-to-ID lookup.
/// It maintains the invariant that terminals come before non-terminals.
#[derive(Debug)]
pub struct SymbolTable {
    /// All symbols, indexed by SymbolId.
    symbols: Vec<Symbol>,

    /// Map from symbol name to ID.
    name_to_id: HashMap<String, SymbolId>,

    /// The user-defined start symbol (set by %start).
    pub start_symbol: Option<SymbolId>,

    /// Number of terminal symbols.
    ntokens: usize,

    /// Next token value to assign.
    next_token_value: i16,
}

impl SymbolTable {
    /// Create a new symbol table with predefined symbols.
    pub fn new() -> Self {
        let mut table = Self {
            symbols: Vec::new(),
            name_to_id: HashMap::new(),
            start_symbol: None,
            ntokens: 0,
            next_token_value: 256, // Start after ASCII
        };

        // Add predefined symbols in the correct order
        // $end (id=0) - end of input marker
        let end_sym = Symbol::terminal("$end").with_value(0);
        table.add_symbol_internal(end_sym);

        // error (id=1) - error token
        let error_sym = Symbol::terminal("error").with_value(256);
        table.add_symbol_internal(error_sym);
        table.next_token_value = 257;

        // $accept (id=2) - augmented start symbol (non-terminal, added later when start is known)
        let accept_sym = Symbol::non_terminal("$accept");
        table.add_symbol_internal(accept_sym);

        // Set ntokens to 2 (only $end and error are terminals so far)
        table.ntokens = 2;

        table
    }

    /// Add a symbol without any special handling (internal use).
    fn add_symbol_internal(&mut self, symbol: Symbol) -> SymbolId {
        let id = SymbolId::new(self.symbols.len() as u16);
        self.name_to_id.insert(symbol.name.clone(), id);
        self.symbols.push(symbol);
        id
    }

    /// Look up a symbol by name, creating it if it doesn't exist.
    pub fn lookup(&mut self, name: &str) -> SymbolId {
        if let Some(&id) = self.name_to_id.get(name) {
            return id;
        }

        // Create a new unknown symbol
        let symbol = Symbol::new(name);
        self.add_symbol_internal(symbol)
    }

    /// Look up a symbol by name without creating it.
    pub fn get(&self, name: &str) -> Option<SymbolId> {
        self.name_to_id.get(name).copied()
    }

    /// Get a symbol by ID.
    pub fn symbol(&self, id: SymbolId) -> &Symbol {
        &self.symbols[id.index()]
    }

    /// Get a mutable reference to a symbol by ID.
    pub fn symbol_mut(&mut self, id: SymbolId) -> &mut Symbol {
        &mut self.symbols[id.index()]
    }

    /// Get the symbol name by ID.
    pub fn name(&self, id: SymbolId) -> &str {
        &self.symbols[id.index()].name
    }

    /// Get the number of symbols.
    pub fn len(&self) -> usize {
        self.symbols.len()
    }

    /// Check if the table is empty.
    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    /// Get the number of terminal symbols.
    pub fn num_terminals(&self) -> usize {
        self.ntokens
    }

    /// Get the number of non-terminal symbols.
    pub fn num_non_terminals(&self) -> usize {
        self.symbols.len() - self.ntokens
    }

    /// Check if a symbol is a terminal.
    pub fn is_terminal(&self, id: SymbolId) -> bool {
        self.symbols[id.index()].is_terminal()
    }

    /// Check if a symbol is a non-terminal.
    pub fn is_non_terminal(&self, id: SymbolId) -> bool {
        self.symbols[id.index()].is_non_terminal()
    }

    /// Declare a symbol as a terminal (token).
    pub fn declare_terminal(&mut self, id: SymbolId) {
        let symbol = &mut self.symbols[id.index()];
        if symbol.class == SymbolClass::Unknown {
            symbol.class = SymbolClass::Terminal;
            if symbol.value.is_none() {
                symbol.value = Some(self.next_token_value);
                self.next_token_value += 1;
            }
        }
    }

    /// Declare a symbol as a terminal with a specific value.
    pub fn declare_terminal_with_value(&mut self, id: SymbolId, value: i16) {
        let symbol = &mut self.symbols[id.index()];
        symbol.class = SymbolClass::Terminal;
        symbol.value = Some(value);
        // Update next_token_value if necessary
        if value >= self.next_token_value {
            self.next_token_value = value + 1;
        }
    }

    /// Declare a symbol as a non-terminal.
    pub fn declare_non_terminal(&mut self, id: SymbolId) {
        let symbol = &mut self.symbols[id.index()];
        if symbol.class == SymbolClass::Unknown {
            symbol.class = SymbolClass::NonTerminal;
        }
    }

    /// Set the type tag for a symbol.
    pub fn set_tag(&mut self, id: SymbolId, tag: String) {
        self.symbols[id.index()].tag = Some(tag);
    }

    /// Set the precedence and associativity for a symbol.
    pub fn set_precedence(&mut self, id: SymbolId, prec: u16, assoc: Associativity) {
        let symbol = &mut self.symbols[id.index()];
        symbol.prec = prec;
        symbol.assoc = assoc;
    }

    /// Declare a terminal by name.
    pub fn declare_terminal_by_name(&mut self, name: &str) -> SymbolId {
        let id = self.lookup(name);
        let symbol = &mut self.symbols[id.index()];
        symbol.class = SymbolClass::Terminal;
        if symbol.value.is_none() {
            symbol.value = Some(self.next_token_value);
            self.next_token_value += 1;
        }
        id
    }

    /// Declare a terminal by name with precedence and associativity.
    pub fn declare_terminal_with_prec(&mut self, name: &str, prec: i16, assoc: Associativity) {
        let id = self.lookup(name);
        let symbol = &mut self.symbols[id.index()];
        symbol.class = SymbolClass::Terminal;
        symbol.prec = prec as u16;
        symbol.assoc = assoc;
        if symbol.value.is_none() {
            symbol.value = Some(self.next_token_value);
            self.next_token_value += 1;
        }
    }

    /// Finalize the symbol table after all symbols have been declared.
    ///
    /// This reorders symbols so that terminals come before non-terminals,
    /// assigns token values, and computes final indices.
    ///
    /// Returns a mapping from old symbol indices to new indices.
    pub fn finalize(&mut self) -> Vec<SymbolId> {
        // Mark any unknown symbols as non-terminals
        for symbol in &mut self.symbols {
            if symbol.class == SymbolClass::Unknown {
                symbol.class = SymbolClass::NonTerminal;
            }
        }

        // Assign token values to terminals that don't have one
        for symbol in &mut self.symbols {
            if symbol.is_terminal() && symbol.value.is_none() {
                symbol.value = Some(self.next_token_value);
                self.next_token_value += 1;
            }
        }

        // Sort symbols: terminals first, then non-terminals
        // Keep track of original positions for remapping
        let mut indices: Vec<usize> = (0..self.symbols.len()).collect();
        indices.sort_by_key(|&i| {
            let is_terminal = self.symbols[i].is_terminal();
            (!is_terminal, i) // Terminals first, then by original index
        });

        // Create new symbol vector in sorted order
        let mut new_symbols = Vec::with_capacity(self.symbols.len());
        let mut old_to_new: Vec<SymbolId> = vec![SymbolId::new(0); self.symbols.len()];

        for (new_idx, &old_idx) in indices.iter().enumerate() {
            old_to_new[old_idx] = SymbolId::new(new_idx as u16);
            new_symbols.push(self.symbols[old_idx].clone());
        }

        self.symbols = new_symbols;

        // Update name_to_id map with new indices
        for (_, id) in self.name_to_id.iter_mut() {
            let old_idx = id.index();
            *id = old_to_new[old_idx];
        }

        // Update start_symbol if set
        if let Some(ref mut start) = self.start_symbol {
            let old_idx = start.index();
            *start = old_to_new[old_idx];
        }

        // Count terminals
        self.ntokens = self.symbols.iter().filter(|s| s.is_terminal()).count();

        old_to_new
    }

    /// Iterate over all symbols.
    pub fn iter(&self) -> impl Iterator<Item = (SymbolId, &Symbol)> {
        self.symbols
            .iter()
            .enumerate()
            .map(|(i, s)| (SymbolId::new(i as u16), s))
    }

    /// Iterate over terminal symbols.
    pub fn terminals(&self) -> impl Iterator<Item = (SymbolId, &Symbol)> {
        self.iter().filter(|(_, s)| s.is_terminal())
    }

    /// Iterate over non-terminal symbols.
    pub fn non_terminals(&self) -> impl Iterator<Item = (SymbolId, &Symbol)> {
        self.iter().filter(|(_, s)| s.is_non_terminal())
    }

    /// Get the index of the first non-terminal symbol.
    pub fn start_symbol_index(&self) -> usize {
        self.ntokens
    }

    /// Create a literal symbol (e.g., for 'x' or '+').
    pub fn lookup_literal(&mut self, ch: char) -> SymbolId {
        let name = format!("'{}'", ch);
        let id = self.lookup(&name);

        // Declare as terminal with ASCII value
        let symbol = &mut self.symbols[id.index()];
        if symbol.class == SymbolClass::Unknown {
            symbol.class = SymbolClass::Terminal;
            symbol.value = Some(ch as i16);
        }

        id
    }

    /// Create a string literal symbol (e.g., for "keyword").
    pub fn lookup_string_literal(&mut self, s: &str) -> SymbolId {
        let name = format!("\"{}\"", s);
        self.lookup(&name)
    }
}

impl Default for SymbolTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_symbol_id() {
        let id = SymbolId::new(42);
        assert_eq!(id.index(), 42);
        assert_eq!(id.to_string(), "S42");
    }

    #[test]
    fn test_symbol_creation() {
        let sym = Symbol::new("foo");
        assert_eq!(sym.name, "foo");
        assert_eq!(sym.class, SymbolClass::Unknown);

        let term = Symbol::terminal("PLUS");
        assert!(term.is_terminal());

        let nonterm = Symbol::non_terminal("expr");
        assert!(nonterm.is_non_terminal());
    }

    #[test]
    fn test_symbol_table_new() {
        let table = SymbolTable::new();

        // Check predefined symbols
        assert_eq!(table.len(), 3);
        assert_eq!(table.name(well_known::END), "$end");
        assert_eq!(table.name(well_known::ERROR), "error");
        assert_eq!(table.name(well_known::ACCEPT), "$accept");

        // Check classifications
        assert!(table.is_terminal(well_known::END));
        assert!(table.is_terminal(well_known::ERROR));
        assert!(table.is_non_terminal(well_known::ACCEPT));
    }

    #[test]
    fn test_symbol_table_lookup() {
        let mut table = SymbolTable::new();

        let id1 = table.lookup("expr");
        let id2 = table.lookup("term");
        let id3 = table.lookup("expr"); // Same as id1

        assert_eq!(id1, id3);
        assert_ne!(id1, id2);
        assert_eq!(table.name(id1), "expr");
        assert_eq!(table.name(id2), "term");
    }

    #[test]
    fn test_symbol_table_declare_terminal() {
        let mut table = SymbolTable::new();

        let id = table.lookup("PLUS");
        table.declare_terminal(id);

        assert!(table.is_terminal(id));
        assert!(table.symbol(id).value.is_some());
    }

    #[test]
    fn test_symbol_table_literal() {
        let mut table = SymbolTable::new();

        let id = table.lookup_literal('+');
        assert!(table.is_terminal(id));
        assert_eq!(table.symbol(id).value, Some('+' as i16));
        assert_eq!(table.name(id), "'+'");
    }

    #[test]
    fn test_symbol_table_finalize() {
        let mut table = SymbolTable::new();

        table.lookup("PLUS");
        table.declare_terminal(table.get("PLUS").unwrap());

        table.lookup("expr");
        table.lookup("term");

        table.finalize();

        // After finalize, unknown symbols become non-terminals
        assert!(table.is_non_terminal(table.get("expr").unwrap()));
        assert!(table.is_non_terminal(table.get("term").unwrap()));
    }

    #[test]
    fn test_symbol_precedence() {
        let mut table = SymbolTable::new();

        let id = table.lookup("PLUS");
        table.declare_terminal(id);
        table.set_precedence(id, 1, Associativity::Left);

        let sym = table.symbol(id);
        assert_eq!(sym.prec, 1);
        assert_eq!(sym.assoc, Associativity::Left);
    }
}
