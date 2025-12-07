//! Grammar file reader (lexer and parser).
//!
//! This module parses yacc/bison grammar files and builds a Grammar structure.
//! It handles all the declarations (%token, %left, %type, etc.) and rules.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use crate::error::{Diagnostics, JayError, Location, Result, SourceSnippet, Warning};

use super::rule::{Grammar, Rule};
use super::symbol::{Associativity, SymbolId};

/// Token types for the lexer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    // Identifiers and literals
    Ident(String),
    Number(i32),
    Char(char),
    String(String),

    // Keywords (% directives)
    Token,    // %token
    Left,     // %left
    Right,    // %right
    Nonassoc, // %nonassoc
    Type,     // %type
    Start,    // %start
    Union,    // %union
    Expect,   // %expect
    Pure,     // %pure_parser (ignored)
    Prec,     // %prec

    // Special tokens
    Mark,      // %%
    LCurl,     // %{
    RCurl,     // %}
    Colon,     // :
    Semicolon, // ;
    Pipe,      // |
    LBrace,    // {
    RBrace,    // }
    LAngle,    // <
    RAngle,    // >
    Comma,     // ,

    // End of file
    Eof,
}

impl Token {
    /// Check if this token is a directive keyword.
    pub fn is_directive(&self) -> bool {
        matches!(
            self,
            Token::Token
                | Token::Left
                | Token::Right
                | Token::Nonassoc
                | Token::Type
                | Token::Start
                | Token::Union
                | Token::Expect
                | Token::Pure
        )
    }
}

/// Lexer for yacc grammar files.
pub struct Lexer<R: Read> {
    reader: BufReader<R>,
    file_name: String,
    line: String,
    line_num: usize,
    col: usize,
    peeked: Option<Token>,
    at_eof: bool,
}

impl<R: Read> Lexer<R> {
    /// Create a new lexer for the given reader.
    pub fn new(reader: R, file_name: impl Into<String>) -> Self {
        Self {
            reader: BufReader::new(reader),
            file_name: file_name.into(),
            line: String::new(),
            line_num: 0,
            col: 0,
            peeked: None,
            at_eof: false,
        }
    }

    /// Get the current location.
    pub fn location(&self) -> Location {
        Location::new(&self.file_name, self.line_num, self.col + 1)
    }

    /// Get a source snippet at the current position.
    pub fn snippet(&self) -> SourceSnippet {
        SourceSnippet::new(&self.line, self.col)
    }

    /// Read the next line from input.
    fn read_line(&mut self) -> Result<bool> {
        self.line.clear();
        self.col = 0;
        match self.reader.read_line(&mut self.line) {
            Ok(0) => {
                self.at_eof = true;
                Ok(false)
            }
            Ok(_) => {
                self.line_num += 1;
                // Remove trailing newline
                if self.line.ends_with('\n') {
                    self.line.pop();
                }
                if self.line.ends_with('\r') {
                    self.line.pop();
                }
                Ok(true)
            }
            Err(e) => Err(JayError::Io(e)),
        }
    }

    /// Get the current character.
    fn current(&self) -> Option<char> {
        self.line[self.col..].chars().next()
    }

    /// Advance to the next character.
    fn advance(&mut self) {
        if let Some(c) = self.current() {
            self.col += c.len_utf8();
        }
    }

    /// Peek at the next character without advancing.
    fn peek_char(&self) -> Option<char> {
        let mut chars = self.line[self.col..].chars();
        chars.next();
        chars.next()
    }

    /// Skip whitespace and comments.
    fn skip_whitespace(&mut self) -> Result<()> {
        loop {
            // Read a new line if we're at the end
            while self.col >= self.line.len() {
                if !self.read_line()? {
                    return Ok(());
                }
            }

            match self.current() {
                Some(' ') | Some('\t') | Some('\r') => {
                    self.advance();
                }
                Some('/') if self.peek_char() == Some('*') => {
                    self.skip_block_comment()?;
                }
                Some('/') if self.peek_char() == Some('/') => {
                    // Line comment - skip rest of line
                    self.col = self.line.len();
                }
                _ => break,
            }
        }
        Ok(())
    }

    /// Skip a block comment /* ... */.
    fn skip_block_comment(&mut self) -> Result<()> {
        let start_loc = self.location();
        let start_snippet = self.snippet();

        // Skip /*
        self.advance();
        self.advance();

        loop {
            while self.col >= self.line.len() {
                if !self.read_line()? {
                    return Err(JayError::UnterminatedComment {
                        location: start_loc,
                        snippet: start_snippet,
                    });
                }
            }

            match self.current() {
                Some('*') if self.peek_char() == Some('/') => {
                    self.advance();
                    self.advance();
                    return Ok(());
                }
                Some(_) => self.advance(),
                None => {}
            }
        }
    }

    /// Read an identifier.
    fn read_ident(&mut self) -> String {
        let start = self.col;
        while let Some(c) = self.current() {
            if c.is_alphanumeric() || c == '_' || c == '.' || c == '$' {
                self.advance();
            } else {
                break;
            }
        }
        self.line[start..self.col].to_string()
    }

    /// Read a number.
    fn read_number(&mut self) -> Result<i32> {
        let start = self.col;

        // Check for hex
        if self.current() == Some('0') {
            if let Some('x') | Some('X') = self.peek_char() {
                self.advance(); // 0
                self.advance(); // x
                while let Some(c) = self.current() {
                    if c.is_ascii_hexdigit() {
                        self.advance();
                    } else {
                        break;
                    }
                }
                let hex_str = &self.line[start + 2..self.col];
                return i32::from_str_radix(hex_str, 16)
                    .map_err(|_| JayError::syntax_error(self.location(), self.snippet()));
            }
        }

        // Decimal number
        while let Some(c) = self.current() {
            if c.is_ascii_digit() {
                self.advance();
            } else {
                break;
            }
        }

        self.line[start..self.col]
            .parse()
            .map_err(|_| JayError::syntax_error(self.location(), self.snippet()))
    }

    /// Read a character literal 'x' or '\n'.
    fn read_char_literal(&mut self) -> Result<char> {
        let start_loc = self.location();
        let start_snippet = self.snippet();

        self.advance(); // Skip opening quote

        let ch = match self.current() {
            Some('\\') => {
                self.advance();
                match self.current() {
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('r') => '\r',
                    Some('\\') => '\\',
                    Some('\'') => '\'',
                    Some('0') => '\0',
                    Some(c) => c,
                    None => {
                        return Err(JayError::UnterminatedString {
                            location: start_loc,
                            snippet: start_snippet,
                        });
                    }
                }
            }
            Some(c) => c,
            None => {
                return Err(JayError::UnterminatedString {
                    location: start_loc,
                    snippet: start_snippet,
                });
            }
        };

        self.advance();

        if self.current() != Some('\'') {
            return Err(JayError::UnterminatedString {
                location: start_loc,
                snippet: start_snippet,
            });
        }
        self.advance(); // Skip closing quote

        Ok(ch)
    }

    /// Read a string literal "...".
    fn read_string_literal(&mut self) -> Result<String> {
        let start_loc = self.location();
        let start_snippet = self.snippet();

        self.advance(); // Skip opening quote
        let mut result = String::new();

        loop {
            match self.current() {
                Some('"') => {
                    self.advance();
                    return Ok(result);
                }
                Some('\\') => {
                    self.advance();
                    match self.current() {
                        Some('n') => result.push('\n'),
                        Some('t') => result.push('\t'),
                        Some('r') => result.push('\r'),
                        Some('\\') => result.push('\\'),
                        Some('"') => result.push('"'),
                        Some(c) => result.push(c),
                        None => {
                            return Err(JayError::UnterminatedString {
                                location: start_loc,
                                snippet: start_snippet,
                            });
                        }
                    }
                    self.advance();
                }
                Some(c) => {
                    result.push(c);
                    self.advance();
                }
                None => {
                    return Err(JayError::UnterminatedString {
                        location: start_loc,
                        snippet: start_snippet,
                    });
                }
            }
        }
    }

    /// Read a % directive.
    fn read_directive(&mut self) -> Result<Token> {
        self.advance(); // Skip %

        // Check for special tokens
        match self.current() {
            Some('%') => {
                self.advance();
                return Ok(Token::Mark);
            }
            Some('{') => {
                self.advance();
                return Ok(Token::LCurl);
            }
            Some('}') => {
                self.advance();
                return Ok(Token::RCurl);
            }
            _ => {}
        }

        // Read directive name
        let name = self.read_ident();

        match name.as_str() {
            "token" => Ok(Token::Token),
            "left" => Ok(Token::Left),
            "right" => Ok(Token::Right),
            "nonassoc" => Ok(Token::Nonassoc),
            "type" => Ok(Token::Type),
            "start" => Ok(Token::Start),
            "union" => Ok(Token::Union),
            "expect" => Ok(Token::Expect),
            "pure_parser" | "pure-parser" => Ok(Token::Pure),
            "prec" => Ok(Token::Prec),
            _ => Err(JayError::syntax_error(self.location(), self.snippet())),
        }
    }

    /// Get the next token.
    pub fn next_token(&mut self) -> Result<Token> {
        if let Some(tok) = self.peeked.take() {
            return Ok(tok);
        }

        self.skip_whitespace()?;

        if self.at_eof || self.col >= self.line.len() {
            if self.at_eof {
                return Ok(Token::Eof);
            }
            if !self.read_line()? {
                return Ok(Token::Eof);
            }
            self.skip_whitespace()?;
            if self.at_eof {
                return Ok(Token::Eof);
            }
        }

        let ch = match self.current() {
            Some(c) => c,
            None => return Ok(Token::Eof),
        };

        match ch {
            'a'..='z' | 'A'..='Z' | '_' | '.' => {
                let ident = self.read_ident();
                Ok(Token::Ident(ident))
            }
            '0'..='9' => {
                let num = self.read_number()?;
                Ok(Token::Number(num))
            }
            '\'' => {
                let ch = self.read_char_literal()?;
                Ok(Token::Char(ch))
            }
            '"' => {
                let s = self.read_string_literal()?;
                Ok(Token::String(s))
            }
            '%' => self.read_directive(),
            ':' => {
                self.advance();
                Ok(Token::Colon)
            }
            ';' => {
                self.advance();
                Ok(Token::Semicolon)
            }
            '|' => {
                self.advance();
                Ok(Token::Pipe)
            }
            '{' => {
                self.advance();
                Ok(Token::LBrace)
            }
            '}' => {
                self.advance();
                Ok(Token::RBrace)
            }
            '<' => {
                self.advance();
                Ok(Token::LAngle)
            }
            '>' => {
                self.advance();
                Ok(Token::RAngle)
            }
            ',' => {
                self.advance();
                Ok(Token::Comma)
            }
            _ => Err(JayError::IllegalCharacter {
                location: self.location(),
                snippet: self.snippet(),
            }),
        }
    }

    /// Peek at the next token without consuming it.
    pub fn peek(&mut self) -> Result<&Token> {
        if self.peeked.is_none() {
            self.peeked = Some(self.next_token()?);
        }
        Ok(self.peeked.as_ref().unwrap())
    }

    /// Read a braced code block { ... }.
    pub fn read_action(&mut self) -> Result<String> {
        let start_loc = self.location();
        let start_snippet = self.snippet();

        let mut result = String::new();
        // Include the opening brace so line counting matches the original source.
        result.push('{');
        let mut depth = 1;

        // We've already consumed the opening brace
        loop {
            // If we're at end of line, add newline and read more
            while self.col >= self.line.len() {
                if !self.read_line()? {
                    return Err(JayError::UnterminatedAction {
                        location: start_loc,
                        snippet: start_snippet,
                    });
                }
                result.push('\n');
            }

            match self.current() {
                Some('{') => {
                    depth += 1;
                    result.push('{');
                    self.advance();
                }
                Some('}') => {
                    depth -= 1;
                    if depth == 0 {
                        self.advance();
                        result.push('}');
                        return Ok(result);
                    }
                    result.push('}');
                    self.advance();
                }
                Some('\'') => {
                    // Character literal in action - copy verbatim
                    result.push('\'');
                    self.advance();
                    while let Some(c) = self.current() {
                        result.push(c);
                        self.advance();
                        if c == '\'' {
                            break;
                        }
                        if c == '\\' {
                            if let Some(c2) = self.current() {
                                result.push(c2);
                                self.advance();
                            }
                        }
                    }
                }
                Some('"') => {
                    // String literal in action - copy verbatim
                    result.push('"');
                    self.advance();
                    while let Some(c) = self.current() {
                        result.push(c);
                        self.advance();
                        if c == '"' {
                            break;
                        }
                        if c == '\\' {
                            if let Some(c2) = self.current() {
                                result.push(c2);
                                self.advance();
                            }
                        }
                    }
                }
                Some('/') if self.peek_char() == Some('*') => {
                    // Block comment in action - copy verbatim
                    result.push_str("/*");
                    self.advance();
                    self.advance();
                    loop {
                        while self.col >= self.line.len() {
                            if !self.read_line()? {
                                return Err(JayError::UnterminatedAction {
                                    location: start_loc,
                                    snippet: start_snippet,
                                });
                            }
                            result.push('\n');
                        }
                        if self.current() == Some('*') && self.peek_char() == Some('/') {
                            result.push_str("*/");
                            self.advance();
                            self.advance();
                            break;
                        }
                        if let Some(c) = self.current() {
                            result.push(c);
                            self.advance();
                        }
                    }
                }
                Some('/') if self.peek_char() == Some('/') => {
                    // Line comment in action - copy rest of line
                    while let Some(c) = self.current() {
                        result.push(c);
                        self.advance();
                    }
                }
                Some(c) => {
                    result.push(c);
                    self.advance();
                }
                None => {}
            }
        }
    }

    /// Read a %{ ... %} text block.
    pub fn read_text_block(&mut self) -> Result<String> {
        let start_loc = self.location();
        let start_snippet = self.snippet();

        let mut result = String::new();

        loop {
            while self.col >= self.line.len() {
                if !self.read_line()? {
                    return Err(JayError::UnterminatedText {
                        location: start_loc,
                        snippet: start_snippet,
                    });
                }
                result.push('\n');
            }

            if self.current() == Some('%') && self.peek_char() == Some('}') {
                self.advance();
                self.advance();
                return Ok(result);
            }

            if let Some(c) = self.current() {
                result.push(c);
                self.advance();
            }
        }
    }

    /// Read a <tag> type tag.
    pub fn read_tag(&mut self) -> Result<String> {
        // We've already consumed the <
        let mut result = String::new();

        while let Some(c) = self.current() {
            if c == '>' {
                self.advance();
                return Ok(result);
            }
            result.push(c);
            self.advance();
        }

        Err(JayError::IllegalTag {
            location: self.location(),
            snippet: self.snippet(),
        })
    }

    /// Read the epilog (everything after the second %%).
    pub fn read_epilog(&mut self) -> Result<String> {
        let mut result = String::new();

        // Read rest of current line
        while let Some(c) = self.current() {
            result.push(c);
            self.advance();
        }

        // Read remaining lines
        while self.read_line()? {
            result.push('\n');
            result.push_str(&self.line);
        }

        Ok(result)
    }

    /// Get the current line number.
    pub fn line_num(&self) -> usize {
        self.line_num
    }
}

/// Parser for yacc grammar files.
pub struct Parser<R: Read> {
    lexer: Lexer<R>,
    grammar: Grammar,
    diagnostics: Diagnostics,
    current_prec: u16,
    defined_tokens: HashSet<String>,
}

impl<R: Read> Parser<R> {
    /// Create a new parser.
    pub fn new(reader: R, file_name: impl Into<String>) -> Self {
        Self {
            lexer: Lexer::new(reader, file_name),
            grammar: Grammar::new(),
            diagnostics: Diagnostics::new(),
            current_prec: 0,
            defined_tokens: HashSet::new(),
        }
    }

    /// Parse the grammar file.
    pub fn parse(mut self) -> Result<(Grammar, Diagnostics)> {
        // Parse declarations section
        self.parse_declarations()?;

        // Expect first %%
        let tok = self.lexer.next_token()?;
        if tok != Token::Mark {
            return Err(JayError::syntax_error(
                self.lexer.location(),
                self.lexer.snippet(),
            ));
        }

        // Parse rules section
        self.parse_rules()?;

        // Check for second %% and epilog
        if let Ok(Token::Mark) = self.lexer.peek().cloned() {
            self.lexer.next_token()?; // consume %%
            self.grammar.epilog = self.lexer.read_epilog()?;
        }

        // Finalize the grammar
        self.finalize_grammar()?;

        Ok((self.grammar, self.diagnostics))
    }

    /// Parse the declarations section.
    fn parse_declarations(&mut self) -> Result<()> {
        loop {
            let tok = self.lexer.next_token()?;

            match tok {
                Token::Mark => {
                    // Put it back - we've reached the rules section
                    self.lexer.peeked = Some(Token::Mark);
                    return Ok(());
                }
                Token::LCurl => {
                    // %{ ... %} - prolog code
                    let start_line = self.lexer.line_num();
                    let text = self.lexer.read_text_block()?;
                    if self.grammar.prolog_line.is_none() {
                        self.grammar.prolog_line = Some(start_line);
                    }
                    self.grammar.prolog.push_str(&text);
                }
                Token::Token => {
                    self.parse_token_decl(None)?;
                }
                Token::Left => {
                    self.current_prec += 1;
                    self.parse_token_decl(Some(Associativity::Left))?;
                }
                Token::Right => {
                    self.current_prec += 1;
                    self.parse_token_decl(Some(Associativity::Right))?;
                }
                Token::Nonassoc => {
                    self.current_prec += 1;
                    self.parse_token_decl(Some(Associativity::NonAssoc))?;
                }
                Token::Type => {
                    self.parse_type_decl()?;
                }
                Token::Start => {
                    self.parse_start_decl()?;
                }
                Token::Union => {
                    self.parse_union_decl()?;
                }
                Token::Expect => {
                    self.parse_expect_decl()?;
                }
                Token::Pure => {
                    // Ignore %pure_parser
                }
                Token::Eof => {
                    return Err(JayError::UnexpectedEof {
                        location: self.lexer.location(),
                    });
                }
                _ => {
                    return Err(JayError::syntax_error(
                        self.lexer.location(),
                        self.lexer.snippet(),
                    ));
                }
            }
        }
    }

    /// Parse %token, %left, %right, %nonassoc declaration.
    fn parse_token_decl(&mut self, assoc: Option<Associativity>) -> Result<()> {
        let mut tag: Option<String> = None;

        // Check for optional <tag>
        if let Token::LAngle = self.lexer.peek()? {
            self.lexer.next_token()?; // consume <
            tag = Some(self.lexer.read_tag()?);
        }

        // Parse token list
        loop {
            match self.lexer.peek()? {
                Token::Ident(_) => {
                    if let Token::Ident(name) = self.lexer.next_token()? {
                        let id = self.grammar.symbols.lookup(&name);
                        self.grammar.symbols.declare_terminal(id);
                        self.defined_tokens.insert(name);

                        if let Some(ref t) = tag {
                            self.grammar.symbols.set_tag(id, t.clone());
                        }

                        if let Some(a) = assoc {
                            self.grammar
                                .symbols
                                .set_precedence(id, self.current_prec, a);
                        }

                        // Check for optional number value
                        if let Token::Number(_) = self.lexer.peek()? {
                            if let Token::Number(val) = self.lexer.next_token()? {
                                self.grammar
                                    .symbols
                                    .declare_terminal_with_value(id, val as i16);
                            }
                        }
                    }
                }
                Token::Char(c) => {
                    let c = *c;
                    self.lexer.next_token()?;
                    let id = self.grammar.symbols.lookup_literal(c);

                    if let Some(a) = assoc {
                        self.grammar
                            .symbols
                            .set_precedence(id, self.current_prec, a);
                    }
                }
                Token::String(s) => {
                    // String literals in token declarations are treated like the C reader:
                    // - single-character strings are character literals
                    // - longer strings become distinct terminals
                    let s = s.clone();
                    self.lexer.next_token()?;

                    let id = if s.chars().count() == 1 {
                        let ch = s.chars().next().unwrap();
                        self.grammar.symbols.lookup_literal(ch)
                    } else {
                        let id = self.grammar.symbols.lookup_string_literal(&s);
                        self.grammar.symbols.declare_terminal(id);
                        id
                    };

                    if let Some(ref t) = tag {
                        self.grammar.symbols.set_tag(id, t.clone());
                    }

                    if let Some(a) = assoc {
                        self.grammar
                            .symbols
                            .set_precedence(id, self.current_prec, a);
                    }
                }
                Token::Comma => {
                    self.lexer.next_token()?;
                }
                _ => break,
            }
        }

        Ok(())
    }

    /// Parse %type declaration.
    fn parse_type_decl(&mut self) -> Result<()> {
        // Expect <tag>
        let tok = self.lexer.next_token()?;
        if tok != Token::LAngle {
            return Err(JayError::syntax_error(
                self.lexer.location(),
                self.lexer.snippet(),
            ));
        }

        let tag = self.lexer.read_tag()?;

        // Parse symbol list
        loop {
            match self.lexer.peek()? {
                Token::Ident(_) => {
                    if let Token::Ident(name) = self.lexer.next_token()? {
                        let id = self.grammar.symbols.lookup(&name);
                        self.grammar.symbols.set_tag(id, tag.clone());
                    }
                }
                Token::Comma => {
                    self.lexer.next_token()?;
                }
                _ => break,
            }
        }

        Ok(())
    }

    /// Parse %start declaration.
    fn parse_start_decl(&mut self) -> Result<()> {
        let tok = self.lexer.next_token()?;

        if let Token::Ident(name) = tok {
            let id = self.grammar.symbols.lookup(&name);
            if self.grammar.symbols.start_symbol.is_some() {
                self.diagnostics.warn(Warning::RestartedSymbol {
                    location: self.lexer.location(),
                });
            }
            self.grammar.symbols.start_symbol = Some(id);
            Ok(())
        } else {
            Err(JayError::syntax_error(
                self.lexer.location(),
                self.lexer.snippet(),
            ))
        }
    }

    /// Parse %union declaration.
    fn parse_union_decl(&mut self) -> Result<()> {
        // Expect {
        let tok = self.lexer.next_token()?;
        if tok != Token::LBrace {
            return Err(JayError::syntax_error(
                self.lexer.location(),
                self.lexer.snippet(),
            ));
        }

        let code = self.lexer.read_action()?;
        self.grammar.union_code = Some(code);
        Ok(())
    }

    /// Parse %expect declaration.
    fn parse_expect_decl(&mut self) -> Result<()> {
        let tok = self.lexer.next_token()?;

        if let Token::Number(n) = tok {
            self.grammar.expected_conflicts = Some(n as usize);
            Ok(())
        } else {
            Err(JayError::syntax_error(
                self.lexer.location(),
                self.lexer.snippet(),
            ))
        }
    }

    /// Parse the rules section.
    fn parse_rules(&mut self) -> Result<()> {
        let mut first_rule_lhs: Option<SymbolId> = None;

        loop {
            match self.lexer.peek()? {
                Token::Eof | Token::Mark => break,
                Token::Ident(_) => {
                    let lhs = self.parse_rule_lhs()?;

                    // Track first rule's LHS as potential start symbol
                    if first_rule_lhs.is_none() {
                        first_rule_lhs = Some(lhs);
                    }

                    self.parse_rule_rhs(lhs)?;
                }
                _ => {
                    return Err(JayError::syntax_error(
                        self.lexer.location(),
                        self.lexer.snippet(),
                    ));
                }
            }
        }

        // Set start symbol if not explicitly declared
        if self.grammar.symbols.start_symbol.is_none() {
            self.grammar.symbols.start_symbol = first_rule_lhs;
        }

        if self.grammar.rules.is_empty() {
            return Err(JayError::NoGrammar {
                location: self.lexer.location(),
            });
        }

        Ok(())
    }

    /// Parse the LHS of a rule.
    fn parse_rule_lhs(&mut self) -> Result<SymbolId> {
        let tok = self.lexer.next_token()?;
        let name = match tok {
            Token::Ident(n) => n,
            _ => {
                return Err(JayError::syntax_error(
                    self.lexer.location(),
                    self.lexer.snippet(),
                ))
            }
        };

        // Expect :
        let tok = self.lexer.next_token()?;
        if tok != Token::Colon {
            return Err(JayError::syntax_error(
                self.lexer.location(),
                self.lexer.snippet(),
            ));
        }

        let id = self.grammar.symbols.lookup(&name);

        // Check if it's a terminal (error)
        if self.defined_tokens.contains(&name) {
            return Err(JayError::TerminalLhs {
                location: self.lexer.location(),
            });
        }

        self.grammar.symbols.declare_non_terminal(id);
        Ok(id)
    }

    /// Parse the RHS of a rule (may have multiple alternatives).
    fn parse_rule_rhs(&mut self, lhs: SymbolId) -> Result<()> {
        loop {
            let line = self.lexer.line_num();
            let (rhs, prec, assoc, action, action_start, action_end) = self.parse_single_rhs()?;

            let rule = Rule {
                lhs,
                rhs,
                prec,
                assoc,
                action,
                line: action_end.unwrap_or(line),
                action_start_line: action_start,
                action_end_line: action_end,
            };
            self.grammar.add_rule(rule);

            // Check for more alternatives or end
            match self.lexer.peek()? {
                Token::Pipe => {
                    self.lexer.next_token()?;
                }
                Token::Semicolon => {
                    self.lexer.next_token()?;
                    break;
                }
                _ => break,
            }
        }

        Ok(())
    }

    /// Parse a single RHS alternative.
    fn parse_single_rhs(
        &mut self,
    ) -> Result<(
        Vec<SymbolId>,
        u16,
        Associativity,
        Option<String>,
        Option<usize>,
        Option<usize>,
    )> {
        let mut rhs = Vec::new();
        let mut prec = 0;
        let mut assoc = Associativity::None;
        let mut action = None;
        let mut action_start = None;
        let mut action_end = None;

        loop {
            match self.lexer.peek()? {
                Token::Ident(_) => {
                    if let Token::Ident(name) = self.lexer.next_token()? {
                        let id = self.grammar.symbols.lookup(&name);
                        rhs.push(id);
                    }
                }
                Token::Char(c) => {
                    let c = *c;
                    self.lexer.next_token()?;
                    let id = self.grammar.symbols.lookup_literal(c);
                    rhs.push(id);
                }
                Token::String(s) => {
                    let s = s.clone();
                    self.lexer.next_token()?;
                    let id = if s.chars().count() == 1 {
                        let ch = s.chars().next().unwrap();
                        self.grammar.symbols.lookup_literal(ch)
                    } else {
                        let id = self.grammar.symbols.lookup_string_literal(&s);
                        self.grammar.symbols.declare_terminal(id);
                        id
                    };
                    rhs.push(id);
                }
                Token::Prec => {
                    self.lexer.next_token()?;

                    // Get the symbol for precedence
                    let tok = self.lexer.next_token()?;
                    let prec_sym = match tok {
                        Token::Ident(name) => self.grammar.symbols.lookup(&name),
                        Token::Char(c) => self.grammar.symbols.lookup_literal(c),
                        _ => {
                            return Err(JayError::syntax_error(
                                self.lexer.location(),
                                self.lexer.snippet(),
                            ))
                        }
                    };

                    let sym = self.grammar.symbols.symbol(prec_sym);
                    prec = sym.prec;
                    assoc = sym.assoc;
                }
                Token::LBrace => {
                    self.lexer.next_token()?;
                    action_start = Some(self.lexer.line_num());
                    action = Some(self.lexer.read_action()?);
                    action_end = Some(self.lexer.line_num());
                }
                Token::Pipe | Token::Semicolon | Token::Eof | Token::Mark => {
                    break;
                }
                _ => {
                    return Err(JayError::syntax_error(
                        self.lexer.location(),
                        self.lexer.snippet(),
                    ));
                }
            }
        }

        Ok((rhs, prec, assoc, action, action_start, action_end))
    }

    /// Finalize the grammar after parsing.
    fn finalize_grammar(&mut self) -> Result<()> {
        // Get start symbol
        let start = match self.grammar.symbols.start_symbol {
            Some(s) => s,
            None => {
                return Err(JayError::NoGrammar {
                    location: self.lexer.location(),
                });
            }
        };

        // Verify start symbol is defined
        let start_name = self.grammar.symbols.name(start).to_string();
        if self.defined_tokens.contains(&start_name) {
            return Err(JayError::TerminalStart {
                location: self.lexer.location(),
                symbol: start_name,
            });
        }

        // Add the augmented start rule
        self.grammar.add_augmented_start_rule(start);

        // Finalize symbol table
        self.grammar.finalize();

        Ok(())
    }
}

/// Parse a grammar from a file.
pub fn parse_file(path: impl AsRef<Path>) -> Result<(Grammar, Diagnostics)> {
    let path = path.as_ref();
    let file = File::open(path).map_err(|_| JayError::open_error(path))?;
    let parser = Parser::new(file, path.display().to_string());
    parser.parse()
}

/// Parse a grammar from a string (for testing).
pub fn parse_string(input: &str, file_name: &str) -> Result<(Grammar, Diagnostics)> {
    let parser = Parser::new(input.as_bytes(), file_name);
    parser.parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lexer_basic() {
        let input = "%token FOO BAR\n%%\nexpr : FOO ;";
        let mut lexer = Lexer::new(input.as_bytes(), "test.y");

        assert_eq!(lexer.next_token().unwrap(), Token::Token);
        assert_eq!(lexer.next_token().unwrap(), Token::Ident("FOO".to_string()));
        assert_eq!(lexer.next_token().unwrap(), Token::Ident("BAR".to_string()));
        assert_eq!(lexer.next_token().unwrap(), Token::Mark);
        assert_eq!(
            lexer.next_token().unwrap(),
            Token::Ident("expr".to_string())
        );
        assert_eq!(lexer.next_token().unwrap(), Token::Colon);
        assert_eq!(lexer.next_token().unwrap(), Token::Ident("FOO".to_string()));
        assert_eq!(lexer.next_token().unwrap(), Token::Semicolon);
        assert_eq!(lexer.next_token().unwrap(), Token::Eof);
    }

    #[test]
    fn test_lexer_char_literal() {
        let input = "'a' '+' '\\n'";
        let mut lexer = Lexer::new(input.as_bytes(), "test.y");

        assert_eq!(lexer.next_token().unwrap(), Token::Char('a'));
        assert_eq!(lexer.next_token().unwrap(), Token::Char('+'));
        assert_eq!(lexer.next_token().unwrap(), Token::Char('\n'));
    }

    #[test]
    fn test_lexer_string_literal() {
        let input = "\"hello\" \"world\\n\"";
        let mut lexer = Lexer::new(input.as_bytes(), "test.y");

        assert_eq!(
            lexer.next_token().unwrap(),
            Token::String("hello".to_string())
        );
        assert_eq!(
            lexer.next_token().unwrap(),
            Token::String("world\n".to_string())
        );
    }

    #[test]
    fn test_lexer_number() {
        let input = "123 0x1F 256";
        let mut lexer = Lexer::new(input.as_bytes(), "test.y");

        assert_eq!(lexer.next_token().unwrap(), Token::Number(123));
        assert_eq!(lexer.next_token().unwrap(), Token::Number(31));
        assert_eq!(lexer.next_token().unwrap(), Token::Number(256));
    }

    #[test]
    fn test_lexer_comment() {
        let input = "FOO /* comment */ BAR // line comment\nBAZ";
        let mut lexer = Lexer::new(input.as_bytes(), "test.y");

        assert_eq!(lexer.next_token().unwrap(), Token::Ident("FOO".to_string()));
        assert_eq!(lexer.next_token().unwrap(), Token::Ident("BAR".to_string()));
        assert_eq!(lexer.next_token().unwrap(), Token::Ident("BAZ".to_string()));
    }

    #[test]
    fn test_parse_simple_grammar() {
        let input = r#"
%token NUMBER
%%
expr : NUMBER ;
"#;
        let (grammar, _diag) = parse_string(input, "test.y").unwrap();

        assert!(grammar.num_rules() > 0);
        assert!(grammar.symbols.get("NUMBER").is_some());
        assert!(grammar.symbols.get("expr").is_some());
    }

    #[test]
    fn test_parse_with_precedence() {
        let input = r#"
%token NUMBER
%left '+' '-'
%left '*' '/'
%%
expr : expr '+' expr
     | expr '*' expr
     | NUMBER
     ;
"#;
        let (grammar, _diag) = parse_string(input, "test.y").unwrap();

        // Check precedence was set
        let plus_id = grammar.symbols.get("'+'").unwrap();
        let plus_sym = grammar.symbols.symbol(plus_id);
        assert_eq!(plus_sym.prec, 1);
        assert_eq!(plus_sym.assoc, Associativity::Left);

        let mult_id = grammar.symbols.get("'*'").unwrap();
        let mult_sym = grammar.symbols.symbol(mult_id);
        assert_eq!(mult_sym.prec, 2);
    }

    #[test]
    fn test_parse_with_action() {
        let input = r#"
%token NUMBER
%%
expr : NUMBER { $$ = $1; }
     ;
"#;
        let (grammar, _diag) = parse_string(input, "test.y").unwrap();

        // Find the NUMBER rule (not augmented)
        let expr_rule = grammar
            .rules
            .iter()
            .find(|r| grammar.symbols.name(r.lhs) == "expr" && !r.rhs.is_empty());

        assert!(expr_rule.is_some());
        assert!(expr_rule.unwrap().action.is_some());
    }

    #[test]
    fn test_parse_with_prolog() {
        let input = r#"
%{
using System;
%}
%token FOO
%%
start : FOO ;
"#;
        let (grammar, _diag) = parse_string(input, "test.y").unwrap();

        assert!(grammar.prolog.contains("using System"));
    }

    #[test]
    fn test_parse_with_type() {
        let input = r#"
%token <int> NUMBER
%type <int> expr
%%
expr : NUMBER ;
"#;
        let (grammar, _diag) = parse_string(input, "test.y").unwrap();

        let num_id = grammar.symbols.get("NUMBER").unwrap();
        let num_sym = grammar.symbols.symbol(num_id);
        assert_eq!(num_sym.tag, Some("int".to_string()));
    }

    #[test]
    fn test_parse_empty_rule() {
        let input = r#"
%token FOO
%%
opt : /* empty */
    | FOO
    ;
"#;
        let (grammar, _diag) = parse_string(input, "test.y").unwrap();

        // Find the empty rule
        let empty_rule = grammar
            .rules
            .iter()
            .find(|r| grammar.symbols.name(r.lhs) == "opt" && r.rhs.is_empty());

        assert!(empty_rule.is_some());
    }

    #[test]
    fn test_parse_multiple_rules() {
        let input = r#"
%token A B C
%%
start : a b c ;
a : A ;
b : B ;
c : C ;
"#;
        let (grammar, _diag) = parse_string(input, "test.y").unwrap();

        // 4 user rules + 1 augmented = 5
        assert_eq!(grammar.num_rules(), 5);
    }

    #[test]
    fn test_error_no_grammar() {
        let input = "%token FOO\n%%\n";
        let result = parse_string(input, "test.y");
        assert!(result.is_err());
    }

    #[test]
    fn test_error_terminal_lhs() {
        let input = r#"
%token FOO
%%
FOO : FOO ;
"#;
        let result = parse_string(input, "test.y");
        assert!(result.is_err());
    }
}
