use crate::lexer::{Lexer, ParseError, Token};
use monist_core::ast::{Atomic, Formula, FormulaArena, Var};
use monist_core::budget::ResourceBudget;
use std::collections::HashMap;

struct ParsedTerm {
    var: Var,
    guard: Option<usize>,
}

pub struct Parser<'a> {
    macros: Option<&'a HashMap<String, (Vec<String>, usize)>>,
    tokens: Vec<Token>,
    cursor: usize,
    arena: &'a mut FormulaArena,
    bound_vars: Vec<String>,
    budget: ResourceBudget,
    current_depth: usize,
    nodes_allocated: usize,
    next_scope_id: usize,
    next_synth_id: usize,
    init_error: Option<ParseError>,
}

impl<'a> Parser<'a> {
    pub fn new(input: &'a str, arena: &'a mut FormulaArena, budget: ResourceBudget) -> Self {
        Self::with_macros(input, arena, None, budget)
    }

    pub fn with_macros(
        input: &'a str,
        arena: &'a mut FormulaArena,
        macros: Option<&'a HashMap<String, (Vec<String>, usize)>>,
        budget: ResourceBudget,
    ) -> Self {
        let mut init_error = None;
        let mut tokens = Vec::new();

        if input.len() > budget.max_bytes {
            init_error = Some(ParseError::Budget(format!(
                "Input Too Large ({} > {} bytes)",
                input.len(),
                budget.max_bytes
            )));
        } else {
            let mut lexer = Lexer::new(input);
            loop {
                match lexer.next_token() {
                    Ok(tok) => {
                        let is_eof = tok == Token::EOF;
                        tokens.push(tok);
                        if !is_eof && tokens.len() > budget.max_tokens {
                            init_error = Some(ParseError::Budget(format!(
                                "Token Limit Exceeded (> {} tokens)",
                                budget.max_tokens
                            )));
                            break;
                        }
                        if is_eof {
                            break;
                        }
                    }
                    Err(e) => {
                        init_error = Some(e);
                        break;
                    }
                }
            }
        }

        if tokens.is_empty() {
            tokens.push(Token::EOF);
        }

        Self {
            macros,
            tokens,
            cursor: 0,
            arena,
            bound_vars: Vec::new(),
            budget,
            current_depth: 0,
            nodes_allocated: 0,
            next_scope_id: 1,
            next_synth_id: 0,
            init_error,
        }
    }

    fn current(&self) -> &Token {
        self.tokens.get(self.cursor).unwrap_or(&Token::EOF)
    }

    fn peek_at(&self, offset: usize) -> &Token {
        self.tokens.get(self.cursor + offset).unwrap_or(&Token::EOF)
    }

    fn advance(&mut self) {
        if self.cursor + 1 < self.tokens.len() {
            self.cursor += 1;
        }
    }

    fn match_token(&mut self, expected: Token) -> bool {
        if self.current() == &expected {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect_token(&mut self, expected: Token, ctx: &str) -> Result<(), ParseError> {
        if self.match_token(expected.clone()) {
            Ok(())
        } else {
            Err(ParseError::Syntax(format!(
                "Expected {:?} {}, found {:?}",
                expected,
                ctx,
                self.current()
            )))
        }
    }

    fn enter_depth(&mut self) -> Result<(), ParseError> {
        self.current_depth += 1;
        if self.current_depth > self.budget.max_depth {
            return Err(ParseError::Budget(format!(
                "Nesting Limit Exceeded (> {})",
                self.budget.max_depth
            )));
        }
        Ok(())
    }

    fn leave_depth(&mut self) {
        self.current_depth = self.current_depth.saturating_sub(1);
    }

    fn alloc(&mut self, formula: Formula) -> Result<usize, ParseError> {
        self.nodes_allocated += 1;
        if self.nodes_allocated > self.budget.max_ast_nodes {
            return Err(ParseError::Budget(format!(
                "AST Node Limit Exceeded (> {})",
                self.budget.max_ast_nodes
            )));
        }
        Ok(self.arena.add(formula))
    }

    fn fresh_scope(&mut self) -> usize {
        let s = self.next_scope_id;
        self.next_scope_id += 1;
        s
    }

    fn fresh_synth(&mut self, prefix: &str) -> Var {
        let id = self.next_synth_id;
        self.next_synth_id += 1;
        Var::Free(format!("{}_{}", prefix, id))
    }

    fn resolve_var(&self, name: &str) -> Var {
        if let Some(pos) = self.bound_vars.iter().rev().position(|v| v == name) {
            Var::Bound(pos)
        } else {
            Var::Free(name.to_string())
        }
    }

    fn shift_bound_var(v: &Var, delta: usize) -> Var {
        match v {
            Var::Bound(k) => Var::Bound(k + delta),
            Var::StCanBound(k, occ) => Var::StCanBound(k + delta, *occ),
            other => other.clone(),
        }
    }

    fn combine_guards(&mut self, g1: Option<usize>, g2: Option<usize>) -> Result<Option<usize>, ParseError> {
        match (g1, g2) {
            (None, None) => Ok(None),
            (Some(a), None) => Ok(Some(a)),
            (None, Some(b)) => Ok(Some(b)),
            (Some(a), Some(b)) => Ok(Some(self.alloc(Formula::Conj(a, b))?)),
        }
    }

    fn wrap_guard(&mut self, guard: Option<usize>, body: usize) -> Result<usize, ParseError> {
        match guard {
            None => Ok(body),
            Some(g) => self.alloc(Formula::Conj(g, body)),
        }
    }

    fn is_relation_token(tok: &Token) -> bool {
        match tok {
            Token::Eq | Token::In | Token::LessThan | Token::Subset => true,
            Token::Ident(s) if s == "subset" => true,
            _ => false,
        }
    }

    pub fn parse_formula(&mut self) -> Result<usize, ParseError> {
        if let Some(err) = self.init_error.clone() {
            return Err(err);
        }
        if self.current() == &Token::EOF {
            return Err(ParseError::Syntax("Empty formula".to_string()));
        }
        let res = self.parse_iff()?;
        if self.current() != &Token::EOF {
            return Err(ParseError::Syntax(format!(
                "Unexpected trailing token: {:?}",
                self.current()
            )));
        }
        Ok(res)
    }

    fn parse_iff(&mut self) -> Result<usize, ParseError> {
        let left = self.parse_impl()?;
        if self.match_token(Token::Iff) {
            self.enter_depth()?;
            let right = self.parse_iff()?;
            self.leave_depth();
            let lr = self.alloc(Formula::Impl(left, right))?;
            let rl = self.alloc(Formula::Impl(right, left))?;
            self.alloc(Formula::Conj(lr, rl))
        } else {
            Ok(left)
        }
    }

    fn parse_impl(&mut self) -> Result<usize, ParseError> {
        let left = self.parse_or()?;
        if self.match_token(Token::Impl) {
            self.enter_depth()?;
            let right = self.parse_impl()?;
            self.leave_depth();
            self.alloc(Formula::Impl(left, right))
        } else {
            Ok(left)
        }
    }

    fn parse_or(&mut self) -> Result<usize, ParseError> {
        let mut left = self.parse_and()?;
        while self.match_token(Token::Or) {
            let right = self.parse_and()?;
            left = self.alloc(Formula::Disj(left, right))?;
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<usize, ParseError> {
        let mut left = self.parse_unary()?;
        while self.match_token(Token::And) {
            let right = self.parse_unary()?;
            left = self.alloc(Formula::Conj(left, right))?;
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<usize, ParseError> {
        if self.match_token(Token::Not) {
            self.enter_depth()?;
            let inner = self.parse_unary()?;
            self.leave_depth();
            self.alloc(Formula::Neg(inner))
        } else if self.match_token(Token::Forall) {
            self.parse_quantifier(false)
        } else if self.match_token(Token::Exists) {
            self.parse_quantifier(true)
        } else {
            self.parse_primary()
        }
    }

    fn parse_quantifier(&mut self, is_exist: bool) -> Result<usize, ParseError> {
        let mut vars = Vec::new();
        while let Token::Ident(var) = self.current().clone() {
            vars.push(var);
            self.advance();
        }
        if vars.is_empty() {
            return Err(ParseError::Syntax(format!(
                "Expected identifier after {}",
                if is_exist { "exists" } else { "forall" }
            )));
        }
        // Accept '.' or ',' separator (matching both monist and parse-strat conventions)
        if !self.match_token(Token::Dot) {
            self.match_token(Token::Comma);
        }

        self.enter_depth()?;
        let mut scopes = Vec::with_capacity(vars.len());
        for var in &vars {
            scopes.push(self.fresh_scope());
            self.bound_vars.push(var.clone());
        }
        let mut inner = self.parse_iff()?;
        for (var, scope_id) in vars.iter().zip(scopes.iter()).rev() {
            self.bound_vars.pop();
            inner = if is_exist {
                self.alloc(Formula::Exist(*scope_id, var.clone(), inner))?
            } else {
                self.alloc(Formula::Univ(*scope_id, var.clone(), inner))?
            };
        }
        self.leave_depth();
        Ok(inner)
    }

    fn parse_term(&mut self) -> Result<ParsedTerm, ParseError> {
        match self.current().clone() {
            Token::Ident(name) => {
                self.advance();
                Ok(ParsedTerm {
                    var: self.resolve_var(&name),
                    guard: None,
                })
            }
            Token::LBrace => self.parse_brace_term(),
            other => Err(ParseError::Syntax(format!(
                "Expected term (identifier or set expression), found {:?}",
                other
            ))),
        }
    }

    fn parse_brace_term(&mut self) -> Result<ParsedTerm, ParseError> {
        self.expect_token(Token::LBrace, "to start set expression")?;
        self.enter_depth()?;

        // Comprehension form: { x | P(x) }
        let is_comp = matches!(self.current(), Token::Ident(_)) && self.peek_at(1) == &Token::Bar;
        if is_comp {
            let var = match self.current().clone() {
                Token::Ident(v) => v,
                _ => unreachable!(),
            };
            self.advance(); // ident
            self.advance(); // '|'
            let scope_id = self.fresh_scope();
            self.bound_vars.push(var.clone());
            let body = self.parse_iff()?;
            self.bound_vars.pop();
            self.expect_token(Token::RBrace, "to close set comprehension")?;
            self.leave_depth();
            let witness = self.fresh_synth("__comp");
            let comp_mem =
                self.alloc(Formula::Atom(Atomic::Mem(Var::Bound(0), witness.clone())))?;
            let linked_body = self.alloc(Formula::Conj(comp_mem, body))?;
            let comp_node = self.alloc(Formula::Comp(scope_id, var, linked_body))?;
            return Ok(ParsedTerm {
                var: witness,
                guard: Some(comp_node),
            });
        }

        // Finite set literal form: {} or { t1, t2, ... }
        let set_var = self.fresh_synth("__set");
        let mut guard: Option<usize> = None;

        if !self.match_token(Token::RBrace) {
            loop {
                let elem = self.parse_term()?;
                guard = self.combine_guards(guard, elem.guard)?;
                let mem_atom = self.alloc(Formula::Atom(Atomic::Mem(elem.var, set_var.clone())))?;
                guard = self.combine_guards(guard, Some(mem_atom))?;
                if !self.match_token(Token::Comma) {
                    break;
                }
            }
            self.expect_token(Token::RBrace, "to close set literal")?;
        }
        self.leave_depth();

        Ok(ParsedTerm {
            var: set_var,
            guard,
        })
    }

    fn parse_relation_with_lhs(&mut self, lhs: ParsedTerm) -> Result<usize, ParseError> {
        let rel = self.current().clone();
        self.advance();
        let rhs = self.parse_term()?;
        let combined_guard = self.combine_guards(lhs.guard, rhs.guard)?;
        let rel_formula = match rel {
            Token::Eq => self.alloc(Formula::Atom(Atomic::Eq(lhs.var, rhs.var)))?,
            Token::In => self.alloc(Formula::Atom(Atomic::Mem(lhs.var, rhs.var)))?,
            Token::LessThan => self.alloc(Formula::Atom(Atomic::Lt(lhs.var, rhs.var)))?,
            Token::Subset => {
                // A subset B  =>  forall __sub. (__sub in A -> __sub in B)
                let scope_id = self.fresh_scope();
                let v1 = Self::shift_bound_var(&lhs.var, 1);
                let v2 = Self::shift_bound_var(&rhs.var, 1);
                let m1 = self.alloc(Formula::Atom(Atomic::Mem(Var::Bound(0), v1)))?;
                let m2 = self.alloc(Formula::Atom(Atomic::Mem(Var::Bound(0), v2)))?;
                let imp = self.alloc(Formula::Impl(m1, m2))?;
                self.alloc(Formula::Univ(scope_id, "__sub".to_string(), imp))?
            }
            Token::Ident(ref s) if s == "subset" => {
                let scope_id = self.fresh_scope();
                let v1 = Self::shift_bound_var(&lhs.var, 1);
                let v2 = Self::shift_bound_var(&rhs.var, 1);
                let m1 = self.alloc(Formula::Atom(Atomic::Mem(Var::Bound(0), v1)))?;
                let m2 = self.alloc(Formula::Atom(Atomic::Mem(Var::Bound(0), v2)))?;
                let imp = self.alloc(Formula::Impl(m1, m2))?;
                self.alloc(Formula::Univ(scope_id, "__sub".to_string(), imp))?
            }
            _ => unreachable!(),
        };
        self.wrap_guard(combined_guard, rel_formula)
    }

    fn parse_primary(&mut self) -> Result<usize, ParseError> {
        if self.match_token(Token::LParen) {
            self.enter_depth()?;
            let inner = self.parse_iff()?;
            self.expect_token(Token::RParen, "to close parenthesized formula")?;
            self.leave_depth();
            return Ok(inner);
        }

        if self.current() == &Token::LBrace {
            let term = self.parse_brace_term()?;
            if Self::is_relation_token(self.current()) {
                return self.parse_relation_with_lhs(term);
            }
            return match term.guard {
                Some(g) => Ok(g),
                None => self.alloc(Formula::Atom(Atomic::Eq(term.var.clone(), term.var))),
            };
        }

        let name = match self.current().clone() {
            Token::Ident(n) => {
                self.advance();
                n
            }
            other => {
                return Err(ParseError::Syntax(format!(
                    "Expected identifier, '(', or '{{', found {:?}",
                    other
                )));
            }
        };

        // Predicate / macro call: Name(arg1, arg2, ...)
        if self.match_token(Token::LParen) {
            self.enter_depth()?;
            let mut args = Vec::new();
            if self.current() != &Token::RParen {
                args.push(self.parse_term()?);
                while self.match_token(Token::Comma) {
                    args.push(self.parse_term()?);
                }
            }
            self.expect_token(Token::RParen, "to close argument list")?;
            self.leave_depth();

            // Combine any guards from term arguments
            let mut arg_guard: Option<usize> = None;
            let mut arg_vars = Vec::with_capacity(args.len());
            for a in args {
                arg_guard = self.combine_guards(arg_guard, a.guard)?;
                arg_vars.push(a.var);
            }

            // Built-in atomic predicates (parity with nf-validate AST)
            if name == "QPair" && arg_vars.len() == 3 {
                let atom = self.alloc(Formula::Atom(Atomic::QPair(
                    arg_vars[0].clone(),
                    arg_vars[1].clone(),
                    arg_vars[2].clone(),
                )))?;
                return self.wrap_guard(arg_guard, atom);
            }
            if name == "QProj1" && arg_vars.len() == 2 {
                let atom = self.alloc(Formula::Atom(Atomic::QProj1(
                    arg_vars[0].clone(),
                    arg_vars[1].clone(),
                )))?;
                return self.wrap_guard(arg_guard, atom);
            }
            if name == "QProj2" && arg_vars.len() == 2 {
                let atom = self.alloc(Formula::Atom(Atomic::QProj2(
                    arg_vars[0].clone(),
                    arg_vars[1].clone(),
                )))?;
                return self.wrap_guard(arg_guard, atom);
            }

            if let Some(macros) = self.macros {
                if let Some((params, formula_idx)) = macros.get(&name) {
                    if params.len() == arg_vars.len() {
                        let expanded = self.expand_macro(*formula_idx, params, &arg_vars, 0)?;
                        return self.wrap_guard(arg_guard, expanded);
                    }
                    return Err(ParseError::Syntax(format!(
                        "Macro '{}' expects {} argument(s), got {}",
                        name,
                        params.len(),
                        arg_vars.len()
                    )));
                }
            }
            return Err(ParseError::Syntax(format!(
                "Unknown macro or predicate '{}'",
                name
            )));
        }

        let lhs = ParsedTerm {
            var: self.resolve_var(&name),
            guard: None,
        };
        if Self::is_relation_token(self.current()) {
            self.parse_relation_with_lhs(lhs)
        } else {
            // Bare propositional identifier P => P = P
            self.alloc(Formula::Atom(Atomic::Eq(lhs.var.clone(), lhs.var)))
        }
    }

    fn expand_macro(
        &mut self,
        root: usize,
        params: &[String],
        args: &[Var],
        binder_depth: usize,
    ) -> Result<usize, ParseError> {
        self.enter_depth()?;
        let f = match self.arena.get(root) {
            Some(f) => f.clone(),
            None => {
                self.leave_depth();
                return Err(ParseError::Syntax(format!(
                    "Invalid macro formula node {}",
                    root
                )));
            }
        };

        let map_var = |v: &Var| -> Var {
            match v {
                Var::Free(s) => {
                    if let Some(pos) = params.iter().position(|p| p == s) {
                        Self::shift_bound_var(&args[pos], binder_depth)
                    } else {
                        v.clone()
                    }
                }
                _ => v.clone(),
            }
        };

        let res = match f {
            Formula::Atom(mut atomic) => {
                match &mut atomic {
                    Atomic::Eq(v1, v2)
                    | Atomic::Mem(v1, v2)
                    | Atomic::Lt(v1, v2)
                    | Atomic::QProj1(v1, v2)
                    | Atomic::QProj2(v1, v2) => {
                        *v1 = map_var(v1);
                        *v2 = map_var(v2);
                    }
                    Atomic::QPair(v1, v2, v3)
                    | Atomic::App(v1, v2, v3)
                    | Atomic::Lam(v1, v2, v3) => {
                        *v1 = map_var(v1);
                        *v2 = map_var(v2);
                        *v3 = map_var(v3);
                    }
                }
                self.alloc(Formula::Atom(atomic))
            }
            Formula::Neg(i) => {
                let ni = self.expand_macro(i, params, args, binder_depth)?;
                self.alloc(Formula::Neg(ni))
            }
            Formula::Conj(l, r) => {
                let nl = self.expand_macro(l, params, args, binder_depth)?;
                let nr = self.expand_macro(r, params, args, binder_depth)?;
                self.alloc(Formula::Conj(nl, nr))
            }
            Formula::Disj(l, r) => {
                let nl = self.expand_macro(l, params, args, binder_depth)?;
                let nr = self.expand_macro(r, params, args, binder_depth)?;
                self.alloc(Formula::Disj(nl, nr))
            }
            Formula::Impl(l, r) => {
                let nl = self.expand_macro(l, params, args, binder_depth)?;
                let nr = self.expand_macro(r, params, args, binder_depth)?;
                self.alloc(Formula::Impl(nl, nr))
            }
            Formula::Univ(_, s, inner) => {
                let new_scope = self.fresh_scope();
                let ninner = self.expand_macro(inner, params, args, binder_depth + 1)?;
                self.alloc(Formula::Univ(new_scope, s, ninner))
            }
            Formula::Exist(_, s, inner) => {
                let new_scope = self.fresh_scope();
                let ninner = self.expand_macro(inner, params, args, binder_depth + 1)?;
                self.alloc(Formula::Exist(new_scope, s, ninner))
            }
            Formula::Comp(_, s, inner) => {
                let new_scope = self.fresh_scope();
                let ninner = self.expand_macro(inner, params, args, binder_depth + 1)?;
                self.alloc(Formula::Comp(new_scope, s, ninner))
            }
        };
        self.leave_depth();
        res
    }
}
