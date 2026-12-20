use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Syntax(String),
    Budget(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Syntax(msg) => write!(f, "Syntax error: {}", msg),
            ParseError::Budget(msg) => write!(f, "Budget exceeded: {}", msg),
        }
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    Ident(String),
    Forall,
    Exists,
    Not,
    And,
    Or,
    Impl,
    Iff,
    Eq,
    In,
    Subset,
    LParen,
    RParen,
    LBrace,
    RBrace,
    Bar,
    Dot,
    Comma,
    LessThan,
    EOF,
}

pub struct Lexer<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    fn remaining(&self) -> &'a str {
        &self.input[self.pos..]
    }

    fn peek_char(&self) -> Option<char> {
        self.remaining().chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.peek_char()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn skip_whitespace(&mut self) {
        while let Some(c) = self.peek_char() {
            if c.is_whitespace() {
                self.advance();
            } else {
                break;
            }
        }
    }

    pub fn next_token(&mut self) -> Result<Token, ParseError> {
        self.skip_whitespace();
        let rem = self.remaining();
        if rem.is_empty() {
            return Ok(Token::EOF);
        }

        // Multi-character operators checked before single-character prefixes (no partial consumption)
        if rem.starts_with("<->") {
            self.pos += 3;
            return Ok(Token::Iff);
        }
        if rem.starts_with("->") {
            self.pos += 2;
            return Ok(Token::Impl);
        }
        if rem.starts_with("/\\") {
            self.pos += 2;
            return Ok(Token::And);
        }
        if rem.starts_with("\\/") {
            self.pos += 2;
            return Ok(Token::Or);
        }

        let c = self.advance().unwrap();
        match c {
            '(' => Ok(Token::LParen),
            ')' => Ok(Token::RParen),
            '{' => Ok(Token::LBrace),
            '}' => Ok(Token::RBrace),
            '|' => Ok(Token::Bar),
            '.' => Ok(Token::Dot),
            ',' => Ok(Token::Comma),
            '=' => Ok(Token::Eq),
            '<' => Ok(Token::LessThan),
            '~' | '¬' => Ok(Token::Not),
            '∀' => Ok(Token::Forall),
            '∃' => Ok(Token::Exists),
            '∧' | '&' => Ok(Token::And),
            '∨' => Ok(Token::Or),
            '→' => Ok(Token::Impl),
            '↔' => Ok(Token::Iff),
            '∈' => Ok(Token::In),
            '⊆' => Ok(Token::Subset),
            _ if c.is_alphabetic() || c == '_' => {
                let mut ident = String::new();
                ident.push(c);
                while let Some(nc) = self.peek_char() {
                    if nc.is_alphanumeric() || nc == '_' {
                        ident.push(self.advance().unwrap());
                    } else {
                        break;
                    }
                }
                match ident.as_str() {
                    "forall" => Ok(Token::Forall),
                    "exists" => Ok(Token::Exists),
                    "in" | "e" => Ok(Token::In),
                    "subset" => Ok(Token::Subset),
                    _ => Ok(Token::Ident(ident)),
                }
            }
            _ => Err(ParseError::Syntax(format!("Unexpected character: '{}'", c))),
        }
    }
}
