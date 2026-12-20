use monist_core::ast::FormulaArena;
use monist_core::budget::ResourceBudget;
use monist_parser::lexer::ParseError;
use monist_parser::parser::Parser;

#[test]
fn test_extreme_nesting_returns_budget_err() {
    let mut arena = FormulaArena::new();
    let budget = ResourceBudget {
        max_bytes: 1_000_000,
        max_tokens: 100_000,
        max_depth: 200,
        ..ResourceBudget::default()
    };

    let mut formula = String::new();
    for _ in 0..250 {
        formula.push('(');
    }
    formula.push_str("x = x");
    for _ in 0..250 {
        formula.push(')');
    }

    let mut parser = Parser::new(&formula, &mut arena, budget);
    let err = parser.parse_formula().expect_err("Expected nesting budget error");
    assert!(matches!(err, ParseError::Budget(_)));
}

#[test]
fn test_token_limit_returns_budget_err() {
    let mut arena = FormulaArena::new();
    let budget = ResourceBudget {
        max_bytes: 1_000_000,
        max_tokens: 100,
        max_ast_nodes: 50_000,
        ..ResourceBudget::default()
    };

    let mut formula = String::from("x = x");
    for _ in 0..60 {
        formula.push_str(" \\/ x = x");
    }

    let mut parser = Parser::new(&formula, &mut arena, budget);
    let err = parser.parse_formula().expect_err("Expected token limit error");
    assert!(matches!(err, ParseError::Budget(_)));
}

#[test]
fn test_ast_node_limit_returns_budget_err() {
    let mut arena = FormulaArena::new();
    let budget = ResourceBudget {
        max_bytes: 1_000_000,
        max_tokens: 100_000,
        max_ast_nodes: 5_000,
        ..ResourceBudget::default()
    };

    let mut formula = String::from("x = x");
    for _ in 0..3_000 {
        formula.push_str(" \\/ x = x");
    }

    let mut parser = Parser::new(&formula, &mut arena, budget);
    let err = parser.parse_formula().expect_err("Expected AST node limit error");
    assert!(matches!(err, ParseError::Budget(_)));
}

#[test]
fn test_large_but_safe_formula() {
    let mut arena = FormulaArena::new();
    let budget = ResourceBudget {
        max_bytes: 1_000_000,
        max_tokens: 100_000,
        max_depth: 500,
        max_ast_nodes: 10_000,
        ..ResourceBudget::default()
    };

    let mut formula = String::new();
    for _ in 0..100 {
        formula.push('(');
    }
    formula.push_str("x = x");
    for _ in 0..100 {
        formula.push(')');
    }

    let mut parser = Parser::new(&formula, &mut arena, budget);
    assert!(parser.parse_formula().is_ok());
}
