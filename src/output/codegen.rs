//! Code generation for the parser.
//!
//! This module generates the parse tables and other code output.

use std::io::Write;

use anyhow::Result;

use crate::grammar::{Grammar, Rule, RuleId, SymbolId};
use crate::lr::{Automaton, LalrResult, StateId};
use crate::parser::{ActionCode, ParseTable};
use crate::Config;

/// Maximum table size (same as C version).
const MAXTABLE: usize = 32500;

/// Trait for writing output with line number tracking.
pub trait OutputWriter: Write {
    /// Get the current output line number.
    fn line_number(&self) -> usize;
    /// Increment the line number.
    fn increment_line(&mut self);
}

/// Simple output writer that tracks line numbers.
pub struct TrackedWriter<W: Write> {
    inner: W,
    line: usize,
}

impl<W: Write> TrackedWriter<W> {
    pub fn new(inner: W) -> Self {
        Self { inner, line: 1 }
    }

    pub fn into_inner(self) -> W {
        self.inner
    }
}

impl<W: Write> Write for TrackedWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        // Count newlines in the buffer
        for &b in buf {
            if b == b'\n' {
                self.line += 1;
            }
        }
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

impl<W: Write> OutputWriter for TrackedWriter<W> {
    fn line_number(&self) -> usize {
        self.line
    }

    fn increment_line(&mut self) {
        self.line += 1;
    }
}

/// Code generator for the parser.
pub struct CodeGenerator<'a> {
    config: &'a Config,
    grammar: &'a Grammar,
    automaton: &'a Automaton,
    lalr: &'a LalrResult,
    parse_table: &'a ParseTable,
    input_file_name: &'a str,

    // Table compression state
    packed: Option<PackedTables>,

    // Processed actions for each rule (indexed by rule id).
    action_info: Option<Vec<Option<ActionInfo>>>,

    // Helper methods extracted from long actions.
    action_methods: Option<Vec<ActionHelper>>,
}

/// Packed parse tables after compression.
#[derive(Debug)]
struct PackedTables {
    /// Base indices for each vector (yySindex, yyRindex, yyGindex combined).
    base: Vec<i16>,
    /// Packed table values.
    table: Vec<i16>,
    /// Check values for table validation.
    check: Vec<i16>,
    /// Default gotos for each non-terminal.
    dgoto: Vec<i16>,
    /// Highest used index in table/check.
    high: usize,
}

/// Information about a rendered semantic action.
#[derive(Debug, Clone)]
struct ActionInfo {
    rendered: String,
    _start_line: usize,
    end_line: usize,
    use_helper: bool,
}

/// Helper method extracted from a long action.
#[derive(Debug, Clone)]
struct ActionHelper {
    _rule_id: RuleId,
    name: String,
    start_line: usize,
    body: String,
}

impl<'a> CodeGenerator<'a> {
    /// Create a new code generator.
    pub fn new(
        config: &'a Config,
        grammar: &'a Grammar,
        automaton: &'a Automaton,
        lalr: &'a LalrResult,
        parse_table: &'a ParseTable,
        input_file_name: &'a str,
    ) -> Self {
        Self {
            config,
            grammar,
            automaton,
            lalr,
            parse_table,
            input_file_name,
            packed: None,
            action_info: None,
            action_methods: None,
        }
    }

    /// Ensure tables are packed (lazy initialization).
    fn ensure_packed(&mut self) {
        if self.packed.is_none() {
            self.packed = Some(self.pack_tables());
        }
    }

    /// Output the prolog section.
    pub fn output_prolog<W: Write>(&self, out: &mut W) -> Result<()> {
        if !self.grammar.prolog.is_empty() {
            if self.config.csharp {
                let line = self.grammar.prolog_line.unwrap_or(1);
                writeln!(out, "#line {} \"{}\"", line, self.input_file_name)?;
            }
            write!(out, "{}", self.grammar.prolog)?;
            self.output_line_directive(out)?;
        }
        Ok(())
    }

    /// Output the local declarations section.
    pub fn output_local<W: Write>(&self, out: &mut W) -> Result<()> {
        if !self.grammar.local.is_empty() {
            if self.config.csharp {
                let line = self.grammar.local_line.unwrap_or(1);
                writeln!(out, "#line {} \"{}\"", line, self.input_file_name)?;
            }
            write!(out, "{}", self.grammar.local)?;
            self.output_line_directive(out)?;
        }
        Ok(())
    }

    /// Output the epilog section.
    pub fn output_epilog<W: Write>(&self, out: &mut W) -> Result<()> {
        if !self.grammar.epilog.is_empty() {
            // Output line directive to point to original source
            if self.config.csharp {
                // Find the line where epilog starts (after second %%)
                writeln!(out, "#line 1 \"{}\"", self.input_file_name)?;
            }
            write!(out, "{}", self.grammar.epilog)?;
            self.output_line_directive(out)?;
        }
        Ok(())
    }

    /// Output a default line directive.
    fn output_line_directive<W: Write>(&self, out: &mut W) -> Result<()> {
        if self.config.csharp {
            writeln!(out, "#line default")?;
        }
        Ok(())
    }

    /// Output helper methods generated for long actions.
    fn output_action_methods<W: Write>(&mut self, out: &mut W) -> Result<()> {
        self.ensure_actions_processed();
        let helpers = self.action_methods.as_ref().unwrap();
        if helpers.is_empty() {
            return Ok(());
        }

        writeln!(out, "/*")?;
        writeln!(
            out,
            " All more than 3 lines long rules are wrapped into a method"
        )?;
        writeln!(out, "*/")?;
        writeln!(out)?;

        for helper in helpers {
            writeln!(out, "void {}", helper.name)?;
            if self.config.csharp {
                writeln!(
                    out,
                    "#line {} \"{}\"",
                    helper.start_line, self.input_file_name
                )?;
            }
            write!(out, "{}", helper.body)?;
            if !helper.body.ends_with('\n') {
                writeln!(out)?;
            }
            writeln!(out)?;
        }

        Ok(())
    }

    /// Ensure semantic actions are processed (rewritten and optionally extracted).
    fn ensure_actions_processed(&mut self) {
        if self.action_info.is_some() {
            return;
        }

        let mut infos: Vec<Option<ActionInfo>> = vec![None; self.grammar.num_rules()];
        let mut helpers: Vec<ActionHelper> = Vec::new();

        for (id, rule) in self.grammar.iter_rules() {
            if id.index() == 0 {
                continue; // Skip augmented rule
            }

            if let Some(action) = &rule.action {
                let rendered = self.rewrite_action(rule, action);
                let start_line = rule
                    .action_start_line
                    .or(rule.action_end_line)
                    .unwrap_or_else(|| rule.line.max(1));
                let end_line = rule
                    .action_end_line
                    .unwrap_or(start_line + rendered.matches('\n').count());
                let line_count = rendered.lines().count();
                let use_helper = line_count > 3;

                if use_helper {
                    let name = format!("case_{}()", id.index());
                    helpers.push(ActionHelper {
                        _rule_id: id,
                        name: name.clone(),
                        start_line,
                        body: rendered.clone(),
                    });
                }

                infos[id.index()] = Some(ActionInfo {
                    rendered,
                    _start_line: start_line,
                    end_line,
                    use_helper,
                });
            }
        }

        self.action_info = Some(infos);
        self.action_methods = Some(helpers);
    }

    /// Rewrite an action by expanding $ references into yyVal/yyVals expressions.
    fn rewrite_action(&self, rule: &Rule, action: &str) -> String {
        #[derive(PartialEq, Eq)]
        enum State {
            Normal,
            String(char),
            LineComment,
            BlockComment,
            Char,
        }

        let bytes = action.as_bytes();
        let mut i = 0;
        let mut out = String::new();
        let mut state = State::Normal;
        let rhs_len = rule.rhs.len() as isize;

        while i < bytes.len() {
            let c = bytes[i] as char;
            match state {
                State::Normal => {
                    if c == '$' {
                        if i + 1 >= bytes.len() {
                            out.push('$');
                            i += 1;
                            continue;
                        }
                        let next = bytes[i + 1] as char;
                        if next == '$' {
                            out.push_str("yyVal");
                            i += 2;
                            continue;
                        }
                        if next == '<' {
                            if let Some((tag, consumed)) = self.parse_tag(bytes, i + 2) {
                                let after = i + 2 + consumed;
                                if after < bytes.len() {
                                    let following = bytes[after] as char;
                                    if following == '$' {
                                        out.push_str(&self.format_lhs_value(Some(&tag)));
                                        i = after + 1;
                                        continue;
                                    } else if following == '-' || following.is_ascii_digit() {
                                        let (offset, consumed_num) =
                                            self.parse_number(bytes, after, rhs_len, following);
                                        out.push_str(&self.format_rhs_value(Some(&tag), offset));
                                        i = after + consumed_num;
                                        continue;
                                    }
                                }
                            }
                        } else if next == '-' || next.is_ascii_digit() {
                            let (offset, consumed_num) =
                                self.parse_number(bytes, i + 1, rhs_len, next);
                            out.push_str(&self.format_rhs_value(None, offset));
                            i += 1 + consumed_num;
                            continue;
                        }

                        out.push('$');
                        i += 1;
                    } else if c == '"' {
                        state = State::String('"');
                        out.push(c);
                        i += 1;
                    } else if c == '\'' {
                        state = State::Char;
                        out.push(c);
                        i += 1;
                    } else if c == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                        state = State::LineComment;
                        out.push_str("//");
                        i += 2;
                    } else if c == '/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                        state = State::BlockComment;
                        out.push_str("/*");
                        i += 2;
                    } else {
                        out.push(c);
                        i += 1;
                    }
                }
                State::String(delim) => {
                    out.push(c);
                    i += 1;
                    if c == '\\' && i < bytes.len() {
                        out.push(bytes[i] as char);
                        i += 1;
                        continue;
                    }
                    if c == delim {
                        state = State::Normal;
                    }
                }
                State::Char => {
                    out.push(c);
                    i += 1;
                    if c == '\\' && i < bytes.len() {
                        out.push(bytes[i] as char);
                        i += 1;
                        continue;
                    }
                    if c == '\'' {
                        state = State::Normal;
                    }
                }
                State::LineComment => {
                    out.push(c);
                    i += 1;
                    if c == '\n' {
                        state = State::Normal;
                    }
                }
                State::BlockComment => {
                    out.push(c);
                    i += 1;
                    if c == '*' && i < bytes.len() && bytes[i] as char == '/' {
                        out.push('/');
                        i += 1;
                        state = State::Normal;
                    }
                }
            }
        }

        out
    }

    /// Parse a tag starting at the given offset (immediately after the '<').
    fn parse_tag(&self, bytes: &[u8], start: usize) -> Option<(String, usize)> {
        let mut tag = String::new();
        let mut idx = start;
        while idx < bytes.len() {
            let ch = bytes[idx] as char;
            if ch == '>' {
                return Some((tag, idx - start + 1));
            }
            tag.push(ch);
            idx += 1;
        }
        None
    }

    /// Parse a (possibly signed) number starting at offset.
    fn parse_number(
        &self,
        bytes: &[u8],
        start: usize,
        rhs_len: isize,
        first: char,
    ) -> (isize, usize) {
        let mut idx = start;
        let mut sign = 1;
        if first == '-' {
            sign = -1;
            idx += 1;
        }
        let mut value: isize = 0;
        while idx < bytes.len() {
            let ch = bytes[idx] as char;
            if ch.is_ascii_digit() {
                value = value * 10 + (ch as isize - '0' as isize);
                idx += 1;
            } else {
                break;
            }
        }
        let offset = sign * value - rhs_len;
        (offset, idx - start)
    }

    /// Format a RHS reference with an optional type tag.
    fn format_rhs_value(&self, tag: Option<&str>, offset: isize) -> String {
        let expr = if offset >= 0 {
            format!("yyVals[{}+yyTop]", offset)
        } else {
            format!("yyVals[{}+yyTop]", offset)
        };
        match tag {
            Some(t) if t != "Object" => format!("(({t}){expr})"),
            _ => expr,
        }
    }

    /// Format $$ with an optional tag.
    fn format_lhs_value(&self, tag: Option<&str>) -> String {
        match tag {
            Some(t) if t != "Object" => format!("(({t})yyVal)"),
            _ => "yyVal".to_string(),
        }
    }

    /// Output the parse tables.
    pub fn output_tables<W: Write>(&mut self, out: &mut W) -> Result<()> {
        self.ensure_actions_processed();
        self.ensure_packed();
        self.output_rule_data(out)?;
        self.output_yydefred(out)?;
        self.output_actions(out)?;
        Ok(())
    }

    /// Output yyLhs and yyLen arrays.
    fn output_rule_data<W: Write>(&mut self, out: &mut W) -> Result<()> {
        let nrules = self.grammar.num_rules();
        let readonly = if self.config.csharp {
            "readonly"
        } else {
            "final"
        };
        let protection = if self.config.csharp { "" } else { " protected" };

        self.output_action_methods(out)?;

        // Output yyLhs array
        write!(out, " {protection} static {readonly} short [] yyLhs  = {{")?;

        // First entry is for rule 0 (augmented rule) - use -1 as sentinel
        write!(out, "{:16},", self.get_lhs_value(RuleId::new(0)))?;

        let mut j = 10;
        for i in 1..nrules {
            if j >= 10 {
                writeln!(out)?;
                j = 1;
            } else {
                j += 1;
            }
            let value = self.get_lhs_value(RuleId::new(i as u16));
            write!(out, "{:5},", value)?;
        }
        writeln!(out, "\n  }};")?;

        // Output yyLen array
        write!(out, " {protection} static {readonly} short [] yyLen = {{")?;

        // First entry (rule 0 - augmented rule has 2 symbols: start and $end)
        write!(out, "{:12},", 2)?;

        j = 10;
        for i in 1..nrules {
            if j >= 10 {
                writeln!(out)?;
                j = 1;
            } else {
                j += 1;
            }
            let rule = self.grammar.rule(RuleId::new(i as u16));
            write!(out, "{:5},", rule.rhs.len())?;
        }
        writeln!(out, "\n  }};")?;

        Ok(())
    }

    /// Output yyDefRed array.
    fn output_yydefred<W: Write>(&self, out: &mut W) -> Result<()> {
        let nstates = self.automaton.num_states();
        let readonly = if self.config.csharp {
            "readonly"
        } else {
            "final"
        };
        let protection = if self.config.csharp { "" } else { "protected" };

        write!(
            out,
            "  {protection} static {readonly} short [] yyDefRed = {{"
        )?;

        // First state
        let first = self.defred_value(StateId::new(0));
        write!(out, "{:13},", first)?;

        let mut j = 10;
        for i in 1..nstates {
            if j < 10 {
                j += 1;
            } else {
                writeln!(out)?;
                j = 1;
            }
            let value = self.defred_value(StateId::new(i as u16));
            write!(out, "{:5},", value)?;
        }

        writeln!(out, "\n  }};")?;
        Ok(())
    }

    /// Get the default reduction value for a state.
    fn defred_value(&self, state: StateId) -> i16 {
        match self.parse_table.default_reduction(state) {
            Some(rule) => rule.index() as i16,
            None => 0,
        }
    }

    /// Output action tables (yySindex, yyRindex, yyGindex, yyTable, yyCheck).
    fn output_actions<W: Write>(&mut self, out: &mut W) -> Result<()> {
        self.ensure_packed();
        let packed = self.packed.as_ref().unwrap();
        let nstates = self.automaton.num_states();
        let nvars = self.grammar.num_non_terminals();
        let readonly = if self.config.csharp {
            "readonly"
        } else {
            "final"
        };

        // Output yySindex (shift index)
        write!(out, "  protected static {readonly} short [] yySindex = {{")?;
        write!(out, "{:13},", packed.base[0])?;

        let mut j = 10;
        for i in 1..nstates {
            if j >= 10 {
                writeln!(out)?;
                j = 1;
            } else {
                j += 1;
            }
            write!(out, "{:5},", packed.base[i])?;
        }

        writeln!(out, "\n  }};")?;

        // Output yyRindex (reduce index)
        write!(out, "  protected static {readonly} short [] yyRindex = {{")?;
        write!(out, "{:13},", packed.base[nstates])?;

        j = 10;
        for i in (nstates + 1)..(2 * nstates) {
            if j >= 10 {
                writeln!(out)?;
                j = 1;
            } else {
                j += 1;
            }
            write!(out, "{:5},", packed.base[i])?;
        }

        writeln!(out, "\n  }};")?;

        // Output yyGindex (goto index) - nvars - 1 entries (skip $accept)
        let effective_nvars = nvars - 1;
        write!(out, "  protected static {readonly} short [] yyGindex = {{")?;
        if effective_nvars > 0 {
            write!(out, "{:13},", packed.base[2 * nstates])?;
        }

        j = 10;
        for i in 1..effective_nvars {
            if j >= 10 {
                writeln!(out)?;
                j = 1;
            } else {
                j += 1;
            }
            write!(out, "{:5},", packed.base[2 * nstates + i])?;
        }

        writeln!(out, "\n  }};")?;

        // Output yyDgoto (default goto) - nvars - 1 entries (skip $accept)
        write!(out, "  protected static {readonly} short [] yyDgoto  = {{")?;
        if effective_nvars > 0 {
            write!(out, "{:14},", packed.dgoto[0])?;
        }

        j = 10;
        for i in 1..effective_nvars {
            if j >= 10 {
                writeln!(out)?;
                j = 1;
            } else {
                j += 1;
            }
            write!(out, "{:5},", packed.dgoto[i])?;
        }

        writeln!(out, "\n  }};")?;

        // Output yyTable
        write!(out, "  protected static {readonly} short [] yyTable = {{")?;
        if !packed.table.is_empty() {
            write!(out, "{:14},", packed.table[0])?;
        }

        j = 10;
        for i in 1..=packed.high {
            if j >= 10 {
                writeln!(out)?;
                j = 1;
            } else {
                j += 1;
            }
            let value = if i < packed.table.len() {
                packed.table[i]
            } else {
                0
            };
            write!(out, "{:5},", value)?;
        }

        writeln!(out, "\n  }};")?;

        // Output yyCheck
        write!(out, "  protected static {readonly} short [] yyCheck = {{")?;
        if !packed.check.is_empty() {
            write!(out, "{:14},", packed.check[0])?;
        }

        j = 10;
        for i in 1..=packed.high {
            if j >= 10 {
                writeln!(out)?;
                j = 1;
            } else {
                j += 1;
            }
            let value = if i < packed.check.len() {
                packed.check[i]
            } else {
                -1
            };
            write!(out, "{:5},", value)?;
        }

        writeln!(out, "\n  }};")?;

        Ok(())
    }

    /// Output token constant definitions.
    pub fn output_token_defines<W: Write>(&self, out: &mut W, prefix: Option<&str>) -> Result<()> {
        for (id, sym) in self.grammar.symbols.terminals() {
            // Skip $end (index 0) and error (index 1)
            if id.index() < 2 {
                continue;
            }

            if self.is_c_identifier(&sym.name) {
                if let Some(pref) = prefix {
                    write!(out, "  {pref} ")?;
                }

                // Handle quoted identifiers
                let name = if sym.name.starts_with('"') {
                    &sym.name[1..sym.name.len() - 1]
                } else {
                    &sym.name
                };

                let value = sym.value.unwrap_or(id.index() as i16);
                writeln!(out, "{} = {};", name, value)?;
            }
        }

        // Output yyErrorCode
        if let Some(pref) = prefix {
            write!(out, "  {pref} ")?;
        }
        let error_value = self
            .grammar
            .symbols
            .symbol(SymbolId::new(1))
            .value
            .unwrap_or(256);
        writeln!(out, "yyErrorCode = {};", error_value)?;

        Ok(())
    }

    /// Output debug tables (yyNames, yyRule).
    pub fn output_debug<W: Write>(&self, out: &mut W) -> Result<()> {
        let prefix = if self.config.debug { "" } else { "//t" };
        let readonly = if self.config.csharp {
            "readonly"
        } else {
            "final"
        };

        // Output yyFinal
        writeln!(
            out,
            "  protected {} int yyFinal = {};",
            if self.config.csharp {
                "const"
            } else {
                "static final"
            },
            self.parse_table.final_state.index()
        )?;

        // Output YYRules class
        writeln!(out, "{prefix} // Put this array into a separate class so it is only initialized if debugging is actually used")?;
        writeln!(
            out,
            "{prefix} // Use MarshalByRefObject to disable inlining"
        )?;
        writeln!(
            out,
            "{prefix} class YYRules {} {{",
            if self.config.csharp {
                ": MarshalByRefObject"
            } else {
                ""
            }
        )?;
        writeln!(
            out,
            "{prefix}  public static {readonly} string [] yyRule = {{"
        )?;

        // Output each rule
        for (id, rule) in self.grammar.iter_rules() {
            if id.index() == 0 {
                continue; // Skip augmented rule
            }

            let lhs_name = self.grammar.symbols.name(rule.lhs);
            write!(out, "{prefix}    \"{lhs_name} :")?;

            for &sym_id in &rule.rhs {
                let sym_name = self.grammar.symbols.name(sym_id);
                let escaped = self.escape_string_literal(sym_name);
                write!(out, " {escaped}")?;
            }

            writeln!(out, "\",")?;
        }

        writeln!(out, "{prefix}  }};")?;
        writeln!(out, "{prefix} public static string getRule (int index) {{")?;
        writeln!(out, "{prefix}    return yyRule [index];")?;
        writeln!(out, "{prefix} }}")?;
        writeln!(out, "{prefix}}}")?;

        // Output yyNames
        self.output_yynames(out)?;

        Ok(())
    }

    /// Output yyNames array.
    fn output_yynames<W: Write>(&self, out: &mut W) -> Result<()> {
        let readonly = if self.config.csharp {
            "readonly"
        } else {
            "final"
        };

        // Find max token value
        let mut max_value = 0i16;
        for (_, sym) in self.grammar.symbols.terminals() {
            if let Some(v) = sym.value {
                if v > max_value {
                    max_value = v;
                }
            }
        }

        // Build symbol name array indexed by value
        let mut symnam: Vec<Option<&str>> = vec![None; (max_value + 1) as usize];
        symnam[0] = Some("end-of-file");

        for (id, sym) in self.grammar.symbols.terminals() {
            if id.index() >= 2 {
                if let Some(v) = sym.value {
                    if v >= 0 && (v as usize) < symnam.len() {
                        symnam[v as usize] = Some(&sym.name);
                    }
                }
            }
        }

        write!(out, "  protected static {readonly} string [] yyNames = {{")?;
        write!(out, "    ")?;

        let mut j = 70;
        for i in 0..symnam.len() {
            if let Some(name) = symnam[i] {
                let escaped = self.escape_yyname(name);
                let k = escaped.len() + 3;
                if j + k > 70 {
                    writeln!(out)?;
                    write!(out, "    ")?;
                    j = k;
                } else {
                    j += k;
                }
                write!(out, "\"{escaped}\",")?;
            } else {
                if j + 5 > 70 {
                    writeln!(out)?;
                    write!(out, "    ")?;
                    j = 5;
                } else {
                    j += 5;
                }
                write!(out, "null,")?;
            }
        }

        writeln!(out, "\n  }};")?;
        Ok(())
    }

    /// Output semantic actions.
    pub fn output_semantic_actions<W: Write>(&mut self, out: &mut W) -> Result<()> {
        self.ensure_actions_processed();
        let infos = self.action_info.as_ref().expect("actions processed");

        for (id, info) in infos.iter().enumerate() {
            let rule_id = RuleId::new(id as u16);
            if rule_id.index() == 0 {
                continue;
            }

            let Some(info) = info else { continue };

            if info.use_helper {
                writeln!(out, "case {}:", rule_id.index())?;
                writeln!(out, "  case_{}();", rule_id.index())?;
                writeln!(out, "  break;")?;
            } else {
                writeln!(out, "case {}:", rule_id.index())?;
                if self.config.csharp {
                    writeln!(out, "#line {} \"{}\"", info.end_line, self.input_file_name)?;
                }
                write!(out, "  {}", info.rendered)?;
                if !info.rendered.ends_with('\n') {
                    writeln!(out)?;
                }
                writeln!(out, "  break;")?;
            }
        }

        Ok(())
    }

    // ========== Table Packing ==========

    /// Pack the parse tables into compressed form.
    fn pack_tables(&self) -> PackedTables {
        let nstates = self.automaton.num_states();
        let nvars = self.grammar.num_non_terminals();
        let ntokens = self.grammar.num_terminals();
        // Skip $accept in goto tables, so effective_nvars = nvars - 1
        let effective_nvars = nvars - 1;
        let nvectors = 2 * nstates + effective_nvars;

        // Build vectors for shifts, reduces, and gotos
        let mut froms: Vec<Vec<i16>> = vec![Vec::new(); nvectors];
        let mut tos: Vec<Vec<i16>> = vec![Vec::new(); nvectors];
        let mut tally: Vec<usize> = vec![0; nvectors];
        let mut width: Vec<i16> = vec![0; nvectors];

        // Process token actions (shifts and reduces)
        self.build_token_actions(
            &mut froms, &mut tos, &mut tally, &mut width, nstates, ntokens,
        );

        // Process goto actions
        let dgoto = self.build_goto_actions(
            &mut froms, &mut tos, &mut tally, &mut width, nstates, nvars,
        );

        // Sort vectors by width and tally
        let order = self.sort_actions(&tally, &width, nvectors);

        // Pack into table and check arrays
        let (base, table, check, high) =
            self.pack_vectors(&froms, &tos, &tally, &width, &order, nvectors, nstates);

        PackedTables {
            base,
            table,
            check,
            dgoto,
            high,
        }
    }

    /// Build shift and reduce action vectors.
    fn build_token_actions(
        &self,
        froms: &mut [Vec<i16>],
        tos: &mut [Vec<i16>],
        tally: &mut [usize],
        width: &mut [i16],
        nstates: usize,
        _ntokens: usize,
    ) {
        for state_id in 0..nstates {
            let state = StateId::new(state_id as u16);
            let actions = self.parse_table.state_actions(state);
            let defred = self.parse_table.default_reduction(state);

            let mut shift_row: Vec<(i16, i16)> = Vec::new();
            let mut reduce_row: Vec<(i16, i16)> = Vec::new();

            for action in actions {
                if action.suppressed != 0 {
                    continue;
                }

                let sym_value = self.get_symbol_value(action.symbol);

                match action.action_code {
                    ActionCode::Shift => {
                        shift_row.push((sym_value, action.number as i16));
                    }
                    ActionCode::Reduce => {
                        // Don't include default reduction
                        if defred != Some(action.rule()) {
                            reduce_row.push((sym_value, action.number as i16));
                        }
                    }
                    _ => {}
                }
            }

            // Store shift vector
            if !shift_row.is_empty() {
                shift_row.sort_by_key(|(v, _)| *v);
                let min = shift_row.first().unwrap().0;
                let max = shift_row.last().unwrap().0;

                froms[state_id] = shift_row.iter().map(|(v, _)| *v).collect();
                tos[state_id] = shift_row.iter().map(|(_, t)| *t).collect();
                tally[state_id] = shift_row.len();
                width[state_id] = max - min + 1;
            }

            // Store reduce vector
            if !reduce_row.is_empty() {
                reduce_row.sort_by_key(|(v, _)| *v);
                let min = reduce_row.first().unwrap().0;
                let max = reduce_row.last().unwrap().0;

                froms[nstates + state_id] = reduce_row.iter().map(|(v, _)| *v).collect();
                tos[nstates + state_id] = reduce_row.iter().map(|(_, r)| *r).collect();
                tally[nstates + state_id] = reduce_row.len();
                width[nstates + state_id] = max - min + 1;
            }
        }
    }

    /// Build goto action vectors and compute default gotos.
    fn build_goto_actions(
        &self,
        froms: &mut [Vec<i16>],
        tos: &mut [Vec<i16>],
        tally: &mut [usize],
        width: &mut [i16],
        nstates: usize,
        nvars: usize,
    ) -> Vec<i16> {
        // Skip $accept (var_idx 0) - it's never used in gotos
        // So we have nvars - 1 entries in dgoto
        let effective_nvars = nvars - 1;
        let mut dgoto = vec![0i16; effective_nvars];

        let goto_map = &self.lalr.goto_map;

        for var_idx in 0..effective_nvars {
            // var_idx 0 corresponds to the first user non-terminal (after $accept)
            // goto_map index 0 is $accept, so we shift by one here
            let map_index = var_idx + 1;
            let (start, end) = goto_map.range_for_var(map_index);

            if start == end {
                continue;
            }

            // Compute default goto (most common target state)
            let mut state_count = vec![0usize; nstates];
            for i in start..end {
                let target = goto_map.to_state_at(i).index();
                state_count[target] += 1;
            }

            let default_state = state_count
                .iter()
                .enumerate()
                .max_by_key(|(_, &count)| count)
                .map(|(i, _)| i)
                .unwrap_or(0);

            dgoto[var_idx] = default_state as i16;

            // Build goto vector excluding default transitions
            let mut goto_row: Vec<(i16, i16)> = Vec::new();
            for i in start..end {
                let from = goto_map.from_state_at(i).index() as i16;
                let to = goto_map.to_state_at(i).index() as i16;
                if to != default_state as i16 {
                    goto_row.push((from, to));
                }
            }

            if !goto_row.is_empty() {
                // goto_map is already sorted by from_state
                let min = goto_row.first().unwrap().0;
                let max = goto_row.last().unwrap().0;

                let symno = 2 * nstates + var_idx;
                froms[symno] = goto_row.iter().map(|(f, _)| *f).collect();
                tos[symno] = goto_row.iter().map(|(_, t)| *t).collect();
                tally[symno] = goto_row.len();
                width[symno] = max - min + 1;
            }
        }

        dgoto
    }

    /// Sort action vectors by width (descending) then tally (descending).
    fn sort_actions(&self, tally: &[usize], width: &[i16], nvectors: usize) -> Vec<usize> {
        let mut order: Vec<usize> = Vec::new();

        for i in 0..nvectors {
            if tally[i] > 0 {
                // Find insertion point
                let t = tally[i];
                let w = width[i];

                let mut j = order.len();
                while j > 0 && width[order[j - 1]] < w {
                    j -= 1;
                }
                while j > 0 && width[order[j - 1]] == w && tally[order[j - 1]] < t {
                    j -= 1;
                }

                order.insert(j, i);
            }
        }

        order
    }

    /// Pack vectors into table and check arrays.
    fn pack_vectors(
        &self,
        froms: &[Vec<i16>],
        tos: &[Vec<i16>],
        tally: &[usize],
        width: &[i16],
        order: &[usize],
        nvectors: usize,
        nstates: usize,
    ) -> (Vec<i16>, Vec<i16>, Vec<i16>, usize) {
        let mut base = vec![0i16; nvectors];
        let mut pos = vec![0i16; order.len()];
        let mut table = vec![0i16; 1000];
        let mut check = vec![-1i16; 1000];
        let mut lowzero = 0usize;
        let mut high = 0usize;

        for (entry_idx, &i) in order.iter().enumerate() {
            // Try to find a matching vector
            let matched =
                self.matching_vector(i, order, entry_idx, froms, tos, tally, width, nstates);

            let place = if let Some(j) = matched {
                base[j] as usize
            } else {
                self.pack_vector(
                    i,
                    froms,
                    tos,
                    tally,
                    &mut table,
                    &mut check,
                    &mut lowzero,
                    &mut high,
                    order,
                    entry_idx,
                    &pos,
                )
            };

            pos[entry_idx] = place as i16;
            base[i] = place as i16;
        }

        table.truncate(high + 1);
        check.truncate(high + 1);

        (base, table, check, high)
    }

    /// Find a matching vector (for table compression).
    fn matching_vector(
        &self,
        vector: usize,
        order: &[usize],
        entry_idx: usize,
        froms: &[Vec<i16>],
        tos: &[Vec<i16>],
        tally: &[usize],
        width: &[i16],
        nstates: usize,
    ) -> Option<usize> {
        // Only match rows, not columns (goto entries)
        if vector >= 2 * nstates {
            return None;
        }

        let i = vector;
        let t = tally[i];
        let w = width[i];

        for prev in (0..entry_idx).rev() {
            let j = order[prev];
            if width[j] != w || tally[j] != t {
                return None;
            }

            // Check if vectors match
            let mut matches = true;
            for k in 0..t {
                if tos[j][k] != tos[i][k] || froms[j][k] != froms[i][k] {
                    matches = false;
                    break;
                }
            }

            if matches {
                return Some(j);
            }
        }

        None
    }

    /// Pack a single vector into the table.
    fn pack_vector(
        &self,
        i: usize,
        froms: &[Vec<i16>],
        tos: &[Vec<i16>],
        tally: &[usize],
        table: &mut Vec<i16>,
        check: &mut Vec<i16>,
        lowzero: &mut usize,
        high: &mut usize,
        _order: &[usize],
        entry_idx: usize,
        pos: &[i16],
    ) -> usize {
        let t = tally[i];
        if t == 0 {
            return 0;
        }

        let from = &froms[i];
        let to = &tos[i];

        // Find starting position
        let mut j = *lowzero as i32 - from[0] as i32;
        for k in 1..t {
            let candidate = *lowzero as i32 - from[k] as i32;
            if candidate > j {
                j = candidate;
            }
        }

        loop {
            j += 1;
            if j == 0 {
                continue;
            }

            let mut ok = true;

            // Check if all positions are available
            for k in 0..t {
                let loc = (j + from[k] as i32) as usize;

                // Grow table if needed
                while loc >= table.len() {
                    if table.len() >= MAXTABLE {
                        panic!("maximum table size exceeded");
                    }
                    let new_size = table.len() + 200;
                    table.resize(new_size, 0);
                    check.resize(new_size, -1);
                }

                if check[loc] != -1 {
                    ok = false;
                    break;
                }
            }

            // Check for duplicate positions
            if ok {
                for prev in 0..entry_idx {
                    if pos[prev] == j as i16 {
                        ok = false;
                        break;
                    }
                }
            }

            if ok {
                // Pack the vector
                for k in 0..t {
                    let loc = (j + from[k] as i32) as usize;
                    table[loc] = to[k];
                    check[loc] = from[k];
                    if loc > *high {
                        *high = loc;
                    }
                }

                // Update lowzero
                while *lowzero < check.len() && check[*lowzero] != -1 {
                    *lowzero += 1;
                }

                return j as usize;
            }
        }
    }

    // ========== Helper Methods ==========

    /// Get the symbol value (token number for terminals, internal value for non-terminals).
    fn get_symbol_value(&self, id: SymbolId) -> i16 {
        let sym = self.grammar.symbols.symbol(id);
        if sym.is_terminal() {
            // For terminals, use the token value
            sym.value.unwrap_or(id.index() as i16)
        } else {
            // For non-terminals, use the index into the non-terminal array
            // This is (symbol_id - ntokens - 1) to skip $accept
            // $accept is the first non-terminal but doesn't get a yyGindex/yyDgoto entry
            let ntokens = self.grammar.num_terminals();
            (id.index() as i16) - (ntokens as i16) - 1
        }
    }

    /// Get the symbol value for yyLhs (special handling for augmented rule).
    fn get_lhs_value(&self, rule_id: RuleId) -> i16 {
        if rule_id.index() == 0 {
            // Augmented rule: use -1 as sentinel (never actually reduced)
            -1
        } else {
            let rule = self.grammar.rule(rule_id);
            self.get_symbol_value(rule.lhs)
        }
    }

    /// Check if a name is a valid C identifier.
    fn is_c_identifier(&self, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }

        // Handle quoted identifiers
        let name = if name.starts_with('"') && name.ends_with('"') {
            &name[1..name.len() - 1]
        } else {
            name
        };

        let mut chars = name.chars();
        let first = match chars.next() {
            Some(c) => c,
            None => return false,
        };

        if !first.is_alphabetic() && first != '_' && first != '$' {
            return false;
        }

        chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    }

    /// Escape a string for use in yyNames.
    fn escape_yyname(&self, name: &str) -> String {
        let mut result = String::new();

        if name.starts_with('"') {
            // String literal - escape the quotes
            result.push_str("\\\"");
            let inner = &name[1..name.len() - 1];
            for c in inner.chars() {
                if c == '\\' {
                    result.push_str("\\\\");
                } else {
                    result.push(c);
                }
            }
            result.push_str("\\\"");
        } else if name.starts_with('\'') {
            // Character literal
            result.push('\'');
            let inner = &name[1..name.len() - 1];
            for c in inner.chars() {
                if c == '\\' {
                    result.push_str("\\\\");
                } else if c == '"' {
                    result.push_str("\\\"");
                } else {
                    result.push(c);
                }
            }
            result.push('\'');
        } else {
            result.push_str(name);
        }

        result
    }

    /// Escape a symbol name for use in yyRule.
    fn escape_string_literal(&self, name: &str) -> String {
        if name.starts_with('"') {
            // String literal - escape internal quotes
            let mut result = String::from("\\\"");
            let inner = &name[1..name.len() - 1];
            for c in inner.chars() {
                if c == '\\' {
                    result.push_str("\\\\");
                } else {
                    result.push(c);
                }
            }
            result.push_str("\\\"");
            result
        } else if name.starts_with('\'') {
            // Character literal
            if name == "'\"'" {
                "'\\\"'".to_string()
            } else {
                let mut result = String::from("'");
                let inner = &name[1..name.len() - 1];
                for c in inner.chars() {
                    if c == '\\' {
                        result.push_str("\\\\");
                    } else {
                        result.push(c);
                    }
                }
                result.push('\'');
                result
            }
        } else {
            name.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_c_identifier() {
        let config = Config::default();
        let grammar = Grammar::new();
        let automaton = Automaton::new();
        let lalr = LalrResult {
            lookaheads: crate::lr::Lookaheads::empty(),
            goto_map: crate::lr::GotoMap::empty(),
        };
        let parse_table = ParseTable::empty();

        let gen = CodeGenerator::new(&config, &grammar, &automaton, &lalr, &parse_table, "test.y");

        assert!(gen.is_c_identifier("foo"));
        assert!(gen.is_c_identifier("FOO_BAR"));
        assert!(gen.is_c_identifier("_private"));
        assert!(gen.is_c_identifier("$special"));
        assert!(gen.is_c_identifier("\"quoted\""));
        assert!(!gen.is_c_identifier("123abc"));
        assert!(!gen.is_c_identifier(""));
        assert!(!gen.is_c_identifier("'c'"));
    }
}
