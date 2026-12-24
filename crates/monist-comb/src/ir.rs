#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Comb {
    S,
    K,
    I,
    B,
    C,
    T,
    Terminal(String),
    Limit(usize, String, Box<Comb>),
    Susp(usize, Box<Comb>), // Okasaki lazy thunk bounded by K-Iteration limit
    Var(String),
    App(Box<Comb>, Box<Comb>),

    // Set operations
    Eq,
    Mem,

    // Logic operations
    Neg,
    Conj,
    Disj,
    Impl,
    Forall,
}

impl Comb {
    pub fn app(self, other: Comb) -> Comb {
        Comb::App(Box::new(self), Box::new(other))
    }
}

impl Comb {
    pub fn contains_var(&self, v: &str) -> bool {
        match self {
            Comb::Var(name) => name == v,
            Comb::App(left, right) => left.contains_var(v) || right.contains_var(v),
            Comb::Limit(_, _, inner) => inner.contains_var(v),
            Comb::Susp(_, inner) => inner.contains_var(v),
            _ => false,
        }
    }

    pub fn abstract_var(self, var: &str) -> Comb {
        if !self.contains_var(var) {
            return Comb::K.app(self);
        }

        match self {
            Comb::Var(name) if name == var => Comb::I,
            Comb::App(left, right) => {
                let left_contains = left.contains_var(var);
                let right_contains = right.contains_var(var);

                if !left_contains && right_contains {
                    if let Comb::Var(name) = &*right {
                        if name == var {
                            return *left;
                        }
                    }
                    Comb::B.app(*left).app(right.abstract_var(var))
                } else if left_contains && !right_contains {
                    Comb::C.app(left.abstract_var(var)).app(*right)
                } else {
                    Comb::S
                        .app(left.abstract_var(var))
                        .app(right.abstract_var(var))
                }
            }
            Comb::Limit(k, m, inner) => Comb::Limit(k, m, Box::new(inner.abstract_var(var))),
            Comb::Susp(k, inner) => Comb::Susp(k, Box::new(inner.abstract_var(var))),
            _ => Comb::K.app(self),
        }
    }

    /// Performs a single SKI/B/C/T/Susp β-reduction step (1-to-1 parity with `UntypedComb.reduceStep`).
    pub fn reduce_step(&self) -> Option<Comb> {
        match self {
            Comb::App(f, x) => match &**f {
                Comb::I => Some((**x).clone()),
                Comb::T => Some((**x).clone()),
                Comb::App(ff, a) => match &**ff {
                    Comb::K => Some((**a).clone()),
                    Comb::App(fff, p) => match &**fff {
                        Comb::S => Some(
                            (**p)
                                .clone()
                                .app((**x).clone())
                                .app((**a).clone().app((**x).clone())),
                        ),
                        Comb::B => Some((**p).clone().app((**a).clone().app((**x).clone()))),
                        Comb::C => Some((**p).clone().app((**x).clone()).app((**a).clone())),
                        _ => {
                            if let Some(f2) = f.reduce_step() {
                                Some(f2.app((**x).clone()))
                            } else {
                                x.reduce_step().map(|x2| (**f).clone().app(x2))
                            }
                        }
                    },
                    _ => {
                        if let Some(f2) = f.reduce_step() {
                            Some(f2.app((**x).clone()))
                        } else {
                            x.reduce_step().map(|x2| (**f).clone().app(x2))
                        }
                    }
                },
                _ => {
                    if let Some(f2) = f.reduce_step() {
                        Some(f2.app((**x).clone()))
                    } else {
                        x.reduce_step().map(|x2| (**f).clone().app(x2))
                    }
                }
            },
            Comb::Susp(0, _) => Some(Comb::Terminal("THUNK_BUDGET_EXHAUSTED".to_string())),
            Comb::Susp(k, inner) => match inner.reduce_step() {
                Some(inner2) => Some(Comb::Susp(k - 1, Box::new(inner2))),
                None => Some((**inner).clone()),
            },
            Comb::Limit(_, _, inner) => Some((**inner).clone()),
            _ => None,
        }
    }

    /// Bounded combinator normalization halting cleanly at `k_limit` (mirrors `UntypedComb.normalize`).
    pub fn normalize(self, k_limit: usize) -> Comb {
        let mut curr = self;
        for step in 0..k_limit {
            match curr.reduce_step() {
                Some(next) => curr = next,
                None => return curr,
            }
            if step + 1 == k_limit && curr.reduce_step().is_some() {
                return Comb::Terminal(format!("K_ITERATION_HALT (Energy Released: {})", k_limit));
            }
        }
        curr
    }
}

/// Finite Strongly Cantorian (SC) lattice for verified Knaster-Tarski least fixpoint checks
/// (1-to-1 parity with `UntypedComb.SCLattice` in `UntypedComb/Fixpoint.lean`).
pub struct SCLattice {
    pub domain: Vec<i64>,
    pub le: Box<dyn Fn(i64, i64) -> bool>,
    pub bottom: i64,
}

impl SCLattice {
    pub fn is_valid(&self) -> bool {
        let refl = self.domain.iter().all(|&x| (self.le)(x, x));
        let antisym = self.domain.iter().all(|&x| {
            self.domain
                .iter()
                .all(|&y| !((self.le)(x, y) && (self.le)(y, x)) || x == y)
        });
        let trans = self.domain.iter().all(|&x| {
            self.domain.iter().all(|&y| {
                self.domain
                    .iter()
                    .all(|&z| !((self.le)(x, y) && (self.le)(y, z)) || (self.le)(x, z))
            })
        });
        let bottom =
            self.domain.contains(&self.bottom) && self.domain.iter().all(|&x| (self.le)(self.bottom, x));
        refl && antisym && trans && bottom
    }

    pub fn is_closed_and_monotone<F: Fn(i64) -> i64>(&self, f: &F) -> bool {
        let closed = self.domain.iter().all(|&x| self.domain.contains(&f(x)));
        let monotone = self.domain.iter().all(|&x| {
            self.domain
                .iter()
                .all(|&y| !(self.le)(x, y) || (self.le)(f(x), f(y)))
        });
        closed && monotone
    }

    pub fn verify_sc_stability<F: Fn(i64) -> i64>(&self, f: F) -> Option<i64> {
        if !self.is_valid() || !self.is_closed_and_monotone(&f) {
            return None;
        }
        let mut current = self.bottom;
        for _ in 0..=self.domain.len() {
            let next = f(current);
            if next == current {
                return Some(current);
            }
            if !(self.le)(current, next) {
                return None;
            }
            current = next;
        }
        None
    }
}

/// Concrete combinator endomorphism `f`: elevates every suspension fuel counter by `+1`
/// (parity with `UntypedComb.bumpThunkFuel`).
pub fn bump_thunk_fuel(comb: Comb) -> Comb {
    match comb {
        Comb::App(a, b) => Comb::App(
            Box::new(bump_thunk_fuel(*a)),
            Box::new(bump_thunk_fuel(*b)),
        ),
        Comb::Susp(k, inner) => Comb::Susp(k + 1, Box::new(bump_thunk_fuel(*inner))),
        Comb::Limit(k, m, inner) => Comb::Limit(k, m, Box::new(bump_thunk_fuel(*inner))),
        other => other,
    }
}

/// Concrete combinator endomorphism `g`: applies one T-shift to every free variable leaf
/// (parity with `UntypedComb.shiftVarLeaves`).
pub fn shift_var_leaves(comb: Comb) -> Comb {
    match comb {
        Comb::Var(s) => Comb::T.app(Comb::Var(s)),
        Comb::App(a, b) => Comb::App(
            Box::new(shift_var_leaves(*a)),
            Box::new(shift_var_leaves(*b)),
        ),
        Comb::Susp(k, inner) => Comb::Susp(k, Box::new(shift_var_leaves(*inner))),
        Comb::Limit(k, m, inner) => Comb::Limit(k, m, Box::new(shift_var_leaves(*inner))),
        other => other,
    }
}

/// Mazza's Interaction Monoid Formalization
/// Provides the mathematical structure for executing bare-metal topological reduction
/// using Girard's Execution Formula, bypassing global type substitution.
pub struct InteractionMonoid {
    // The base combinator alphabet representing endomorphisms
    pub f: Box<dyn Fn(Comb) -> Comb>,
    pub g: Box<dyn Fn(Comb) -> Comb>,
    pub c: Box<dyn Fn(Comb) -> Comb>,
    pub c_star: Box<dyn Fn(Comb) -> Comb>,
}

impl InteractionMonoid {
    /// Concrete, law-bearing `InteractionMonoid` over combinator endomorphisms
    /// satisfying `c_star(c(x)) == x` and `f(g(x)) == g(f(x))`
    /// (parity with `UntypedComb.canonicalInteractionMonoid`).
    pub fn canonical() -> Self {
        Self {
            f: Box::new(bump_thunk_fuel),
            g: Box::new(shift_var_leaves),
            c: Box::new(|x| Comb::Terminal("PORT_C".to_string()).app(x)),
            c_star: Box::new(|x| match x {
                Comb::App(tag, inner) if matches!(&*tag, Comb::Terminal(s) if s == "PORT_C") => {
                    *inner
                }
                other => other,
            }),
        }
    }

    /// Calculates the companion bracket mapping: [x, y] = f(x) + g(y)
    /// Mathematically constructs the physical DAG paths for 2-SIC reductions.
    pub fn companion_bracket(&self, x: Comb, y: Comb) -> Comb {
        Comb::App(Box::new((self.f)(x)), Box::new((self.g)(y)))
    }

    /// Bounded Girard Execution Formula over feedback cycle weights
    /// (parity with `UntypedComb.executePathFeedback`).
    pub fn execute_path_feedback(
        sigma: i64,
        feedback_weights: &[i64],
        k_limit: usize,
    ) -> Result<i64, &'static str> {
        let cycle_sum: i64 = feedback_weights.iter().copied().sum();
        if k_limit == 0 {
            if sigma + cycle_sum < 0 {
                Err("NegativeWeightCycle: Topological regression exceeded stability bounds")
            } else {
                Ok(sigma + cycle_sum)
            }
        } else if cycle_sum < 0 {
            Err("NegativeWeightCycle: Negative feedback cycle detected")
        } else {
            Ok(sigma + cycle_sum)
        }
    }

    /// Girard's Execution Formula specialized to a single feedback step `(sigma, mu_bullet)`.
    pub fn execute_path_weight(
        sigma: i64,
        mu_bullet: i64,
        k_limit: usize,
    ) -> Result<i64, &'static str> {
        if k_limit == 0 {
            if sigma + mu_bullet < 0 {
                Err("NegativeWeightCycle: Topological regression exceeded stability bounds")
            } else {
                Ok(sigma + mu_bullet)
            }
        } else {
            Self::execute_path_feedback(sigma, &[mu_bullet], k_limit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_abstract_identity() {
        // \x. x -> I
        let x = Comb::Var("x".to_string());
        let abs = x.abstract_var("x");
        assert_eq!(abs, Comb::I);
    }

    #[test]
    fn test_abstract_const() {
        // \x. y -> K y
        let y = Comb::Var("y".to_string());
        let abs = y.clone().abstract_var("x");
        assert_eq!(abs, Comb::K.app(y));
    }

    #[test]
    fn test_abstract_app_s() {
        // \x. x x -> S I I
        let x = Comb::Var("x".to_string());
        let app = x.clone().app(x.clone());
        let abs = app.abstract_var("x");
        assert_eq!(abs, Comb::S.app(Comb::I).app(Comb::I));
    }

    #[test]
    fn test_abstract_app_b() {
        // \x. y x -> B y I (or similar based on optimizations)
        let x = Comb::Var("x".to_string());
        let y = Comb::Var("y".to_string());
        let app = y.clone().app(x.clone());
        let _abs = app.abstract_var("x");
        // Due to optimization: left=y (doesn't contain x), right=x (is exactly x)
        // It returns left, which is y (eta reduction).
        // Let's test a slightly more complex one: \x. y (z x)
        let z = Comb::Var("z".to_string());
        let app2 = y.clone().app(z.clone().app(x.clone()));
        let abs2 = app2.abstract_var("x");
        // left=y, right=z x
        // left doesn't contain x, right contains x
        // B y (\x. z x) -> B y z
        assert_eq!(abs2, Comb::B.app(y).app(z));
    }

    #[test]
    fn test_abstract_app_c() {
        // \x. (x y) z
        let x = Comb::Var("x".to_string());
        let y = Comb::Var("y".to_string());
        let z = Comb::Var("z".to_string());
        let app = x.clone().app(y.clone()).app(z.clone());
        let abs = app.abstract_var("x");
        // left = x y (contains x)
        // right = z (doesn't contain x)
        // C (\x. x y) z -> C ((\x. x) y) z -> wait, \x. x y -> left contains, right doesn't -> C (\x. x y) z -> C ((\x.x) y? no.
        // \x. x y -> right=y, left=x -> left contains, right doesn't -> C (\x. x) y -> C I y.
        // So \x. (x y) z -> left = x y, right = z -> C (\x. x y) z -> C (C I y) z
        assert_eq!(abs, Comb::C.app(Comb::C.app(Comb::I).app(y)).app(z));
    }

    #[test]
    fn test_abstract_over_limit_and_susp() {
        let x = Comb::Var("x".to_string());
        let lim = Comb::Limit(10, "0".to_string(), Box::new(x.clone()));
        assert_eq!(
            lim.abstract_var("x"),
            Comb::Limit(10, "0".to_string(), Box::new(Comb::I))
        );

        let susp = Comb::Susp(5, Box::new(x));
        assert_eq!(susp.abstract_var("x"), Comb::Susp(5, Box::new(Comb::I)));
    }

    #[test]
    fn test_cpu_ski_normalization_and_thunk_budget() {
        let term = Comb::S
            .app(Comb::K)
            .app(Comb::K)
            .app(Comb::Var("z".to_string()));
        assert_eq!(term.normalize(100), Comb::Var("z".to_string()));

        let exhausted = Comb::Susp(0, Box::new(Comb::I.app(Comb::Var("a".to_string()))));
        assert_eq!(
            exhausted.normalize(10),
            Comb::Terminal("THUNK_BUDGET_EXHAUSTED".to_string())
        );

        let omega = Comb::S.app(Comb::I).app(Comb::I);
        let div = omega.clone().app(omega);
        assert_eq!(
            div.normalize(10),
            Comb::Terminal("K_ITERATION_HALT (Energy Released: 10)".to_string())
        );
    }

    #[test]
    fn test_canonical_interaction_monoid_laws_and_sc_lattice_fixpoint() {
        let im = InteractionMonoid::canonical();
        let sample = Comb::Susp(2, Box::new(Comb::Var("x".into()).app(Comb::I)));
        assert_eq!((im.c_star)((im.c)(sample.clone())), sample);
        assert_eq!((im.f)((im.g)(sample.clone())), (im.g)((im.f)(sample)));
        assert_eq!(InteractionMonoid::execute_path_feedback(3, &[1, 2], 5), Ok(6));
        assert!(InteractionMonoid::execute_path_feedback(0, &[1, -3], 5).is_err());

        let lat = SCLattice {
            domain: vec![0, 1, 2, 3],
            le: Box::new(|a, b| a <= b),
            bottom: 0,
        };
        assert_eq!(
            lat.verify_sc_stability(|x| if x < 2 { x + 1 } else { 2 }),
            Some(2)
        );
        // Non-monotone function must be rejected
        assert_eq!(lat.verify_sc_stability(|x| 3 - x), None);
    }
}
