//! Lexer with significant indentation.
//!
//! Indentation policy of this prototype (to be confirmed by the language owner):
//! * only spaces may be used for indentation; a tab in indentation is an error,
//! * any positive number of spaces opens a block, but every line of the block
//!   must use exactly the same width, and a dedent must return to an
//!   indentation level that is still open,
//! * blank lines and comment-only lines (`# ...`) do not affect indentation,
//! * newlines inside parentheses do not end a statement.

mod token;

pub use token::{Keyword, Token, TokenKind, KEYWORDS};

use crate::diagnostics::{Diagnostic, Span};
use crate::source::Source;

/// Largest literal magnitude the lexer accepts (2^63); range checks per type
/// happen in semantic analysis.
const MAX_LITERAL: u128 = 9_223_372_036_854_775_808;

pub fn lex(source: &Source) -> Result<Vec<Token>, Diagnostic> {
    Lexer::new(&source.text).run()
}

struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    line_start: usize,
    tokens: Vec<Token>,
    indents: Vec<usize>,
    depth: usize,
}

impl Lexer {
    fn new(text: &str) -> Self {
        Lexer {
            chars: text.chars().collect(),
            pos: 0,
            line: 1,
            line_start: 0,
            tokens: Vec::new(),
            indents: vec![0],
            depth: 0,
        }
    }

    fn col(&self) -> usize {
        self.pos - self.line_start + 1
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.pos + 1).copied()
    }

    fn span(&self, len: usize) -> Span {
        Span::new(self.line, self.col(), len)
    }

    fn push(&mut self, kind: TokenKind, span: Span) {
        self.tokens.push(Token { kind, span });
    }

    /// Consumes a `\n` and moves to the next line.
    fn consume_newline(&mut self) {
        self.pos += 1;
        self.line += 1;
        self.line_start = self.pos;
    }

    fn run(mut self) -> Result<Vec<Token>, Diagnostic> {
        let mut at_line_start = true;
        loop {
            if at_line_start && self.depth == 0 {
                let mut width = 0;
                while let Some(c) = self.peek() {
                    match c {
                        ' ' => {
                            width += 1;
                            self.pos += 1;
                        }
                        '\t' => {
                            return Err(Diagnostic::error(
                                "tabs are not allowed in indentation",
                                self.span(1),
                            )
                            .with_label("use spaces instead")
                            .with_note("ScriptForge indentation uses spaces only"));
                        }
                        _ => break,
                    }
                }
                match self.peek() {
                    None => break,
                    Some('\n') => {
                        self.consume_newline();
                        continue;
                    }
                    Some('\r') => {
                        self.pos += 1;
                        continue;
                    }
                    Some('#') => {
                        while let Some(c) = self.peek() {
                            if c == '\n' {
                                break;
                            }
                            self.pos += 1;
                        }
                        continue;
                    }
                    _ => {}
                }
                self.handle_indentation(width)?;
                at_line_start = false;
            }

            let Some(c) = self.peek() else { break };
            match c {
                ' ' | '\t' | '\r' => self.pos += 1,
                '#' => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.pos += 1;
                    }
                }
                '\n' => {
                    if self.depth == 0 {
                        let span = self.span(1);
                        self.push(TokenKind::Newline, span);
                        at_line_start = true;
                    }
                    self.consume_newline();
                }
                '0'..='9' => self.lex_number()?,
                '"' => self.lex_string()?,
                '\'' => self.lex_char()?,
                c if c.is_alphabetic() || c == '_' => self.lex_word(),
                _ => self.lex_symbol(c)?,
            }
        }

        if self.depth > 0 {
            return Err(Diagnostic::error("unclosed parenthesis", self.span(1))
                .with_label("`(` is never closed"));
        }
        if !matches!(
            self.tokens.last().map(|t| &t.kind),
            None | Some(TokenKind::Newline)
        ) {
            let span = self.span(1);
            self.push(TokenKind::Newline, span);
        }
        while self.indents.len() > 1 {
            self.indents.pop();
            let span = self.span(1);
            self.push(TokenKind::Dedent, span);
        }
        let span = self.span(1);
        self.push(TokenKind::Eof, span);
        Ok(self.tokens)
    }

    fn handle_indentation(&mut self, width: usize) -> Result<(), Diagnostic> {
        let top = *self.indents.last().unwrap();
        let span = Span::new(self.line, 1, width.max(1));
        if width > top {
            self.indents.push(width);
            self.push(TokenKind::Indent, span);
        } else if width < top {
            while width < *self.indents.last().unwrap() {
                self.indents.pop();
                self.push(TokenKind::Dedent, span);
            }
            if width != *self.indents.last().unwrap() {
                return Err(Diagnostic::error("inconsistent indentation", span)
                    .with_label("does not match any outer indentation level")
                    .with_note(format!(
                        "this line is indented by {width} spaces, but the enclosing blocks use {}",
                        self.indent_levels_text()
                    )));
            }
        }
        Ok(())
    }

    fn indent_levels_text(&self) -> String {
        self.indents
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn lex_word(&mut self) {
        let start = self.pos;
        let col = self.col();
        while matches!(self.peek(), Some(c) if c.is_alphanumeric() || c == '_') {
            self.pos += 1;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let span = Span::new(self.line, col, self.pos - start);
        let kind = match text.as_str() {
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            other => match Keyword::from_str(other) {
                Some(k) => TokenKind::Keyword(k),
                None => TokenKind::Ident(text),
            },
        };
        self.push(kind, span);
    }

    fn lex_number(&mut self) -> Result<(), Diagnostic> {
        let start = self.pos;
        let line = self.line;
        let col = self.col();
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.pos += 1;
        }
        let mut is_fraction = false;
        if self.peek() == Some('.') && matches!(self.peek_next(), Some(c) if c.is_ascii_digit()) {
            is_fraction = true;
            self.pos += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        // exponent: 1e10, 2.5E-3 (only if digits follow, so `1else` stays an error)
        if matches!(self.peek(), Some('e') | Some('E')) {
            let sign = matches!(self.peek_next(), Some('+') | Some('-')) as usize;
            let digit_at = self.chars.get(self.pos + 1 + sign).copied();
            if matches!(digit_at, Some(c) if c.is_ascii_digit()) {
                is_fraction = true;
                self.pos += 1 + sign;
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        let digits_len = self.pos - start;

        let kind = match self.peek() {
            Some('L') => {
                if is_fraction {
                    return Err(Diagnostic::error(
                        "the `L` suffix is only valid on integer literals",
                        Span::new(line, col, digits_len + 1),
                    ));
                }
                self.pos += 1;
                TokenKind::Long(self.parse_int(&text, line, col, digits_len + 1)?)
            }
            Some('f') => {
                self.pos += 1;
                TokenKind::Float(text.parse::<f64>().unwrap_or(0.0))
            }
            _ if is_fraction => TokenKind::Double(text.parse::<f64>().unwrap_or(0.0)),
            _ => TokenKind::Int(self.parse_int(&text, line, col, digits_len)?),
        };

        let len = self.pos - start;
        if matches!(self.peek(), Some(c) if c.is_alphanumeric() || c == '_') {
            return Err(Diagnostic::error(
                "invalid suffix on number literal",
                Span::new(line, col, len + 1),
            )
            .with_note("valid suffixes are `L` (long) and `f` (float)"));
        }
        self.push(kind, Span::new(line, col, len));
        Ok(())
    }

    fn parse_int(
        &self,
        text: &str,
        line: usize,
        col: usize,
        len: usize,
    ) -> Result<u128, Diagnostic> {
        match text.parse::<u128>() {
            Ok(v) if v <= MAX_LITERAL => Ok(v),
            _ => Err(Diagnostic::error(
                "integer literal is too large",
                Span::new(line, col, len),
            )),
        }
    }

    fn lex_string(&mut self) -> Result<(), Diagnostic> {
        let line = self.line;
        let col = self.col();
        let start = self.pos;
        self.pos += 1;
        let mut value = String::new();
        loop {
            match self.peek() {
                None | Some('\n') => {
                    return Err(Diagnostic::error(
                        "unterminated string literal",
                        Span::new(line, col, 1),
                    )
                    .with_label("string starts here but is never closed"));
                }
                Some('"') => {
                    self.pos += 1;
                    break;
                }
                Some('\\') => value.push(self.lex_escape()?),
                Some(c) => {
                    value.push(c);
                    self.pos += 1;
                }
            }
        }
        let len = self.pos - start;
        self.push(TokenKind::Str(value), Span::new(line, col, len));
        Ok(())
    }

    fn lex_char(&mut self) -> Result<(), Diagnostic> {
        let line = self.line;
        let col = self.col();
        let start = self.pos;
        self.pos += 1;
        let value = match self.peek() {
            None | Some('\n') | Some('\'') => {
                return Err(
                    Diagnostic::error("invalid char literal", Span::new(line, col, 1))
                        .with_note("a char literal contains exactly one character, e.g. 'a'"),
                );
            }
            Some('\\') => self.lex_escape()?,
            Some(c) => {
                self.pos += 1;
                c
            }
        };
        if self.peek() != Some('\'') {
            return Err(Diagnostic::error(
                "invalid char literal",
                Span::new(line, col, self.pos - start),
            )
            .with_note("a char literal contains exactly one character, e.g. 'a'"));
        }
        self.pos += 1;
        let len = self.pos - start;
        self.push(TokenKind::Char(value), Span::new(line, col, len));
        Ok(())
    }

    /// Reads an escape sequence; the current character is the backslash.
    fn lex_escape(&mut self) -> Result<char, Diagnostic> {
        let span = self.span(2);
        self.pos += 1;
        let c = match self.peek() {
            Some('n') => '\n',
            Some('t') => '\t',
            Some('r') => '\r',
            Some('0') => '\0',
            Some('\\') => '\\',
            Some('"') => '"',
            Some('\'') => '\'',
            Some(other) => {
                return Err(Diagnostic::error(
                    format!("unknown escape sequence `\\{other}`"),
                    span,
                ));
            }
            None => return Err(Diagnostic::error("unterminated escape sequence", span)),
        };
        self.pos += 1;
        Ok(c)
    }

    fn lex_symbol(&mut self, c: char) -> Result<(), Diagnostic> {
        let span1 = self.span(1);
        let span2 = self.span(2);
        let next = self.peek_next();
        let (kind, len) = match c {
            '(' => {
                self.depth += 1;
                (TokenKind::LParen, 1)
            }
            ')' => {
                if self.depth == 0 {
                    return Err(Diagnostic::error("unmatched `)`", span1));
                }
                self.depth -= 1;
                (TokenKind::RParen, 1)
            }
            ':' => (TokenKind::Colon, 1),
            ',' => (TokenKind::Comma, 1),
            '.' => (TokenKind::Dot, 1),
            '-' if next == Some('>') => (TokenKind::Arrow, 2),
            '+' if next == Some('=') => (TokenKind::PlusAssign, 2),
            '-' if next == Some('=') => (TokenKind::MinusAssign, 2),
            '*' if next == Some('=') => (TokenKind::StarAssign, 2),
            '/' if next == Some('=') => (TokenKind::SlashAssign, 2),
            '%' if next == Some('=') => (TokenKind::PercentAssign, 2),
            '=' if next == Some('=') => (TokenKind::EqEq, 2),
            '=' => (TokenKind::Assign, 1),
            '!' if next == Some('=') => (TokenKind::NotEq, 2),
            '<' if next == Some('=') => (TokenKind::Le, 2),
            '<' => (TokenKind::Lt, 1),
            '>' if next == Some('=') => (TokenKind::Ge, 2),
            '>' => (TokenKind::Gt, 1),
            '+' => (TokenKind::Plus, 1),
            '-' => (TokenKind::Minus, 1),
            '*' => (TokenKind::Star, 1),
            '/' => (TokenKind::Slash, 1),
            '%' => (TokenKind::Percent, 1),
            other => {
                return Err(Diagnostic::error(
                    format!("unexpected character `{other}`"),
                    span1,
                ));
            }
        };
        self.pos += len;
        self.push(kind, if len == 2 { span2 } else { span1 });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<TokenKind> {
        lex(&Source::new("t.sf", text))
            .unwrap()
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    fn err(text: &str) -> String {
        lex(&Source::new("t.sf", text)).unwrap_err().message
    }

    #[test]
    fn lexes_typed_declaration() {
        use TokenKind::*;
        assert_eq!(
            kinds("int age = 31\n"),
            vec![
                Ident("int".into()),
                Ident("age".into()),
                Assign,
                Int(31),
                Newline,
                Eof
            ]
        );
    }

    #[test]
    fn emits_indent_and_dedent() {
        use TokenKind::*;
        let k = kinds("if true:\n    print(1)\nprint(2)\n");
        assert!(k.contains(&Indent));
        assert!(k.contains(&Dedent));
        let indent = k.iter().position(|t| *t == Indent).unwrap();
        let dedent = k.iter().position(|t| *t == Dedent).unwrap();
        assert!(indent < dedent);
    }

    #[test]
    fn closes_blocks_at_end_of_file() {
        use TokenKind::*;
        let k = kinds("while true:\n    break");
        assert_eq!(&k[k.len() - 3..], &[Newline, Dedent, Eof]);
    }

    #[test]
    fn blank_and_comment_lines_do_not_affect_indentation() {
        let k = kinds("if true:\n\n    # comment\n    print(1)\n");
        assert_eq!(k.iter().filter(|t| **t == TokenKind::Indent).count(), 1);
    }

    #[test]
    fn literal_suffixes() {
        use TokenKind::*;
        let k = kinds("5L 1.5f 2.5 7");
        assert_eq!(&k[..4], &[Long(5), Float(1.5), Double(2.5), Int(7)]);
        let k = kinds("1e3 2.5e-1 3e2f 1E+2");
        assert_eq!(
            &k[..4],
            &[Double(1000.0), Double(0.25), Float(300.0), Double(100.0)]
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert!(err("\tint x = 1\n").contains("tabs"));
        assert!(err("if true:\n        a = 1\n    b = 2\n").contains("inconsistent"));
        assert!(err("String s = \"abc\n").contains("unterminated"));
        assert!(err("int x = 1 @ 2\n").contains("unexpected character"));
        assert!(err("x = 1.5L\n").contains("suffix"));
        assert!(err("x = 'ab'\n").contains("char literal"));
        assert!(err("x = (1\n").contains("unclosed"));
    }
}
