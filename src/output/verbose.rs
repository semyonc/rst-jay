//! Verbose output generation (y.output) matching the original jay format.

use std::collections::BTreeMap;
use std::io::Write;

use anyhow::Result;

use crate::grammar::{analysis::GrammarAnalysis, Grammar, RuleId, SymbolId};
use crate::lr::{Automaton, LalrResult, StateId};
use crate::parser::{ActionCode, ConflictKind, ParseTable};

/// Writer for verbose output compatible with the original jay.
pub struct VerboseWriter<'a> {
    grammar: &'a Grammar,
    analysis: GrammarAnalysis,
    automaton: &'a Automaton,
    #[allow(dead_code)]
    lalr: &'a LalrResult,
    parse_table: &'a ParseTable,
}

impl<'a> VerboseWriter<'a> {
    /// Create a new verbose writer.
    pub fn new(
        grammar: &'a Grammar,
        automaton: &'a Automaton,
        lalr: &'a LalrResult,
        parse_table: &'a ParseTable,
        _input_file_name: &'a str,
    ) -> Self {
        let analysis = GrammarAnalysis::new(grammar);
        Self {
            grammar,
            analysis,
            automaton,
            lalr,
            parse_table,
        }
    }

    /// Write the complete verbose output.
    pub fn write<W: Write>(&self, out: &mut W) -> Result<()> {
        self.write_grammar(out)?;
        self.write_states(out)?;
        self.write_unused(out)?;
        self.write_conflict_summary(out)?;
        self.write_footer(out)?;
        Ok(())
    }

    /// Print grammar rules in the original layout.
    fn write_grammar<W: Write>(&self, out: &mut W) -> Result<()> {
        let mut last_lhs: Option<SymbolId> = None;

        for (id, rule) in self.grammar.iter_rules() {
            let num = id.index();
            let lhs = rule.lhs;
            let lhs_name = self.grammar.symbols.name(lhs);

            if last_lhs == Some(lhs) {
                write!(out, "{:4}  ", num)?;
                for _ in 0..(lhs_name.len() + 1) {
                    write!(out, " ")?;
                }
                write!(out, "|")?;
            } else {
                if num != 0 {
                    writeln!(out)?;
                }
                write!(out, "{:4}  {} :", num, lhs_name)?;
            }

            if !rule.rhs.is_empty() {
                for sym in &rule.rhs {
                    write!(out, " {}", self.grammar.symbols.name(*sym))?;
                }
            }
            writeln!(out)?;
            last_lhs = Some(lhs);
        }

        writeln!(out, "\x0c")?;
        Ok(())
    }

    /// Write all states with items and actions.
    fn write_states<W: Write>(&self, out: &mut W) -> Result<()> {
        for (idx, state) in self.automaton.states.iter().enumerate() {
            if idx != 0 {
                writeln!(out)?;
                writeln!(out)?;
            }
            writeln!(out, "state {}", state.id.index())?;
            self.write_core(out, state.id)?;
            self.write_nulls(out, state.id)?;
            self.write_actions(out, state.id)?;
        }
        Ok(())
    }

    /// Write the core items of a state.
    fn write_core<W: Write>(&self, out: &mut W, state: StateId) -> Result<()> {
        let state_obj = &self.automaton.states[state.index()];
        for item in &state_obj.items {
            let idx = item.index();
            let rule_id = self.rule_for_item(idx);
            let rrhs = &self.analysis.rrhs;
            let rule = self.grammar.rule(rule_id);
            let start = rrhs[rule_id.index()];
            let dot_pos = idx - start;

            write!(out, "\t{} : ", self.grammar.symbols.name(rule.lhs))?;
            // Symbols before the dot keep the trailing space (matches C output)
            for (i, sym) in rule.rhs.iter().enumerate() {
                if i < dot_pos {
                    write!(out, "{} ", self.grammar.symbols.name(*sym))?;
                }
            }

            write!(out, ".")?;

            // Symbols after the dot are space-prefixed but not space-suffixed
            for sym in rule.rhs.iter().skip(dot_pos) {
                write!(out, " {}", self.grammar.symbols.name(*sym))?;
            }

            writeln!(out, "  ({})", rule_id.index())?;
        }
        Ok(())
    }

    /// Find the rule corresponding to an ritem index.
    fn rule_for_item(&self, ritem_index: usize) -> RuleId {
        for (i, window) in self.analysis.rrhs.windows(2).enumerate() {
            if ritem_index >= window[0] && ritem_index < window[1] {
                return RuleId::new(i as u16);
            }
        }
        RuleId::new(0)
    }

    /// Write nullable reductions (rules with empty RHS) appearing in the state.
    fn write_nulls<W: Write>(&self, out: &mut W, state: StateId) -> Result<()> {
        let mut nulls: Vec<RuleId> = Vec::new();
        for action in self.parse_table.state_actions(state) {
            if action.action_code == ActionCode::Reduce && action.suppressed < 2 {
                let rule = action.rule();
                if self.grammar.rule(rule).rhs.is_empty() && !nulls.contains(&rule) {
                    nulls.push(rule);
                }
            }
        }
        for rule in &nulls {
            let lhs_name = self.grammar.symbols.name(self.grammar.rule(*rule).lhs);
            writeln!(out, "\t{} : .  ({})", lhs_name, rule.index())?;
        }
        writeln!(out)?;
        Ok(())
    }

    /// Write actions (shifts, reduces, gotos) for a state.
    fn write_actions<W: Write>(&self, out: &mut W, state: StateId) -> Result<()> {
        let defred = self.parse_table.default_reduction(state);
        let mut has_reduction = false;
        let final_state = self.parse_table.final_state;
        let actions = self.parse_table.state_actions(state);

        let is_accept_state = self.automaton.states[state.index()]
            .items
            .iter()
            .any(|item| {
                let rule_id = self.rule_for_item(item.index());
                if rule_id.index() != 0 {
                    return false;
                }
                let start = self.analysis.rrhs[rule_id.index()];
                let dot_pos = item.index() - start;
                let rule = self.grammar.rule(rule_id);
                dot_pos + 1 == rule.rhs.len()
            });

        let mut accept_printed = false;
        if state == final_state || is_accept_state {
            writeln!(out, "\t$end  accept")?;
            accept_printed = true;
        }

        // Shifts: use parser actions on terminals (non-suppressed shifts)
        for action in actions {
            if action.action_code == ActionCode::Shift && action.suppressed == 0 {
                if action.symbol.index() == 0 && accept_printed {
                    continue;
                }
                let sym_name = self.grammar.symbols.name(action.symbol);
                if action.symbol.index() == 0 {
                    writeln!(out, "\t{}  accept", sym_name)?;
                } else {
                    writeln!(out, "\t{}  shift {}", sym_name, action.target_state().index())?;
                }
            }
        }

        // Reductions (non-default)
        if !actions.is_empty() {
            for action in actions {
                if action.action_code == ActionCode::Reduce
                    && action.suppressed == 0
                    && Some(action.rule()) != defred
                {
                    let sym_name = self.grammar.symbols.name(action.symbol);
                    writeln!(out, "\t{}  reduce {}", sym_name, action.rule().index())?;
                    has_reduction = true;
                }
            }

            if let Some(rule) = defred {
                writeln!(out, "\t.  reduce {}", rule.index())?;
                has_reduction = true;
            }

            if !has_reduction {
                writeln!(out, "\t.  error")?;
            }
        }

        // Gotos (non-terminals)
        let shifts = &self.automaton.shifts[state.index()];
        let has_goto = shifts
            .transitions
            .iter()
            .any(|(sym, _)| self.grammar.symbols.is_non_terminal(*sym));
        if has_goto {
            writeln!(out)?;
        }
        for (sym, target) in &shifts.transitions {
            if self.grammar.symbols.is_non_terminal(*sym) {
                writeln!(
                    out,
                    "\t{}  goto {}",
                    self.grammar.symbols.name(*sym),
                    target.index()
                )?;
            }
        }

        Ok(())
    }

    /// Write unused rules (if any), matching original wording.
    fn write_unused<W: Write>(&self, out: &mut W) -> Result<()> {
        if self.parse_table.unused_rules.is_empty() {
            return Ok(());
        }

        writeln!(out)?;
        writeln!(out)?;
        writeln!(out, "Rules never reduced:")?;
        for rule_id in &self.parse_table.unused_rules {
            let rule = self.grammar.rule(*rule_id);
            write!(out, "\t{} :", self.grammar.symbols.name(rule.lhs))?;
            for sym in &rule.rhs {
                write!(out, " {}", self.grammar.symbols.name(*sym))?;
            }
            writeln!(out, "  ({})", rule_id.index())?;
        }
        Ok(())
    }

    /// Summarize conflicts per state, similar to log_conflicts in C version.
    fn write_conflict_summary<W: Write>(&self, out: &mut W) -> Result<()> {
        if self.parse_table.conflicts.is_empty() {
            return Ok(());
        }

        writeln!(out)?;
        writeln!(out)?;

        let mut per_state: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for c in &self.parse_table.conflicts {
            let entry = per_state.entry(c.state.index()).or_default();
            match c.kind {
                ConflictKind::ShiftReduce { .. } => entry.0 += 1,
                ConflictKind::ReduceReduce { .. } => entry.1 += 1,
            }
        }

        for (state, (sr, rr)) in per_state {
            write!(out, "State {} contains ", state)?;
            if sr == 1 {
                write!(out, "1 shift/reduce conflict")?;
            } else if sr > 1 {
                write!(out, "{} shift/reduce conflicts", sr)?;
            }
            if sr > 0 && rr > 0 {
                write!(out, ", ")?;
            }
            if rr == 1 {
                write!(out, "1 reduce/reduce conflict")?;
            } else if rr > 1 {
                write!(out, "{} reduce/reduce conflicts", rr)?;
            }
            writeln!(out, ".")?;
        }

        Ok(())
    }

    /// Footer with grammar/state counts.
    fn write_footer<W: Write>(&self, out: &mut W) -> Result<()> {
        writeln!(out)?;
        writeln!(out)?;
        writeln!(
            out,
            "{} terminals, {} nonterminals",
            self.grammar.num_terminals(),
            self.grammar.num_non_terminals()
        )?;
        writeln!(
            out,
            "{} grammar rules, {} states",
            self.grammar.num_rules(),
            self.automaton.num_states()
        )?;
        Ok(())
    }
}
