pub mod lexer;
pub mod parser;

#[cfg(test)]
mod tests {
    use super::lexer::ParseError;
    use super::parser::Parser;
    use monist_core::ast::{Atomic, Formula, FormulaArena, Var};
    use monist_core::budget::ResourceBudget;
    use monist_core::graph::{EvalConfig, GraphArena};

    #[test]
    fn test_parse_equality() {
        let mut arena = FormulaArena::new();
        let mut parser = Parser::new("x = y", &mut arena, ResourceBudget::default());
        let id = parser.parse_formula().unwrap();
        assert_eq!(
            arena.get(id),
            Some(&Formula::Atom(Atomic::Eq(
                Var::Free("x".to_string()),
                Var::Free("y".to_string())
            )))
        );
    }

    #[test]
    fn test_parse_logic() {
        let mut arena = FormulaArena::new();
        let mut parser = Parser::new("x = y /\\ y in z", &mut arena, ResourceBudget::default());
        let id = parser.parse_formula().unwrap();

        let left = Formula::Atom(Atomic::Eq(
            Var::Free("x".to_string()),
            Var::Free("y".to_string()),
        ));
        let right = Formula::Atom(Atomic::Mem(
            Var::Free("y".to_string()),
            Var::Free("z".to_string()),
        ));

        assert_eq!(arena.get(0), Some(&left));
        assert_eq!(arena.get(1), Some(&right));
        assert_eq!(arena.get(id), Some(&Formula::Conj(0, 1)));
    }

    #[test]
    fn test_forall_dot_and_comma() {
        for input in ["forall x . x = y", "forall x , x = y", "∀ x . x = y"] {
            let mut arena = FormulaArena::new();
            let mut parser = Parser::new(input, &mut arena, ResourceBudget::default());
            let id = parser.parse_formula().unwrap();
            let inner = Formula::Atom(Atomic::Eq(Var::Bound(0), Var::Free("y".to_string())));
            assert_eq!(arena.get(0), Some(&inner));
            assert_eq!(arena.get(id), Some(&Formula::Univ(1, "x".to_string(), 0)));
        }
    }

    #[test]
    fn test_unicode_iff_and_subset() {
        let mut arena = FormulaArena::new();
        let mut parser = Parser::new(
            "(A ⊆ B ∧ B subset C) ↔ (A ⊆ C)",
            &mut arena,
            ResourceBudget::default(),
        );
        let id = parser.parse_formula().expect("Unicode operators must parse");
        let res = GraphArena::evaluate_formula_with_config(
            &arena,
            id,
            &EvalConfig::default(),
            &ResourceBudget::default(),
        );
        assert!(res.is_ok());
    }

    #[test]
    fn test_russell_comprehension_membership_does_not_truncate() {
        let mut arena = FormulaArena::new();
        let mut parser = Parser::new(
            "{x | ~(x in x)} in {x | ~(x in x)}",
            &mut arena,
            ResourceBudget::default(),
        );
        let id = parser.parse_formula().expect("Russell formula must parse completely");
        let res = GraphArena::evaluate_formula_with_config(
            &arena,
            id,
            &EvalConfig::default(),
            &ResourceBudget::default(),
        );
        assert!(res.is_err(), "Russell comprehension must fail stratification");
    }

    #[test]
    fn test_kuratowski_set_literals_and_quine_atom() {
        let mut arena = FormulaArena::new();
        let mut p1 = Parser::new(
            "{{x}, {x, y}} = {{a}, {a, b}}",
            &mut arena,
            ResourceBudget::default(),
        );
        let id1 = p1.parse_formula().expect("Kuratowski pair must parse");
        assert!(GraphArena::evaluate_formula_with_config(
            &arena,
            id1,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        )
        .is_ok());

        let mut p2 = Parser::new("Omega = {Omega}", &mut arena, ResourceBudget::default());
        let id2 = p2.parse_formula().expect("Quine atom literal must parse");
        assert!(GraphArena::evaluate_formula_with_config(
            &arena,
            id2,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        )
        .is_err());
        assert!(GraphArena::evaluate_formula_with_config(
            &arena,
            id2,
            &EvalConfig::new_checked(["V", "Empty"], Vec::<&str>::new(), ["Omega"]).unwrap(),
            &ResourceBudget::default(),
        )
        .is_ok());
    }

    #[test]
    fn test_eof_and_error_handling_no_panics() {
        let mut arena = FormulaArena::new();
        let mut p1 = Parser::new("x = y garbage", &mut arena, ResourceBudget::default());
        assert!(matches!(p1.parse_formula(), Err(ParseError::Syntax(_))));

        let mut p2 = Parser::new("(x = y", &mut arena, ResourceBudget::default());
        assert!(matches!(p2.parse_formula(), Err(ParseError::Syntax(_))));

        let mut p3 = Parser::new("x <- y", &mut arena, ResourceBudget::default());
        assert!(matches!(p3.parse_formula(), Err(ParseError::Syntax(_))));

        let mut p4 = Parser::new("x = y [z]", &mut arena, ResourceBudget::default());
        assert!(matches!(p4.parse_formula(), Err(ParseError::Syntax(_))));
    }
}
