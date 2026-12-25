use crate::ir::Comb;
use monist_core::ast::{Atomic, Formula, FormulaArena, Var};
use monist_core::budget::ResourceBudget;
use monist_core::eval::ExecutionLimits;
use monist_core::graph::{EvalConfig, GraphArena};
use std::collections::HashMap;

pub struct Compiler<'a> {
    arena: &'a FormulaArena,
    /// Minimum required level keyed by `(var_name, binder_id)` so shadowed bound
    /// variables across nested quantifiers never collide (`0` = free variable).
    min_levels: HashMap<(String, usize), i32>,
    next_binder_id: usize,
}

impl<'a> Compiler<'a> {
    pub fn new(arena: &'a FormulaArena) -> Self {
        Self {
            arena,
            min_levels: HashMap::new(),
            next_binder_id: 1,
        }
    }

    pub fn compile(&mut self, root: usize) -> Comb {
        self.compile_internal(root, None)
    }

    /// Compiles a formula into combinators while wrapping quantified and comprehension bodies
    /// inside fuel-bounded Okasaki suspensions (`Comb::Susp(k_limit, ...)`, mirroring
    /// `UntypedComb.compileWithThunks`).
    pub fn compile_with_suspensions(&mut self, root: usize, k_limit: usize) -> Comb {
        self.compile_internal(root, Some(k_limit))
    }

    fn compile_internal(&mut self, root: usize, susp_fuel: Option<usize>) -> Comb {
        // Step 1: Extract canonical constraints under EvalConfig::default()
        let budget = ResourceBudget::default();
        let limits = GraphArena::from_formula(self.arena, root, &EvalConfig::default(), &budget)
            .ok()
            .and_then(|graph| ExecutionLimits::compute_for_graph(&graph));

        // Step 2: Compute scoped min required levels for T-weaking
        self.min_levels.clear();
        self.next_binder_id = 1;
        let mut binder_ids = HashMap::new();
        self.assign_binder_ids(root, &mut binder_ids);
        self.compute_min_levels(root, 0, &mut Vec::new(), &binder_ids);

        // Step 3: Compile with scoped binder environment
        let compiled = self.compile_with_env(root, 0, &mut Vec::new(), &binder_ids, susp_fuel);

        // Step 4: Map ExecutionLimits into the IR
        if let Some(lim) = limits {
            Comb::Limit(lim.max_k_iterations, lim.mcm.to_string(), Box::new(compiled))
        } else {
            compiled
        }
    }

    fn assign_binder_ids(&mut self, root: usize, binder_ids: &mut HashMap<usize, usize>) {
        let Some(formula) = self.arena.get(root) else {
            return;
        };
        match formula {
            Formula::Atom(_) => {}
            Formula::Neg(inner) => self.assign_binder_ids(*inner, binder_ids),
            Formula::Conj(l, r) | Formula::Disj(l, r) | Formula::Impl(l, r) => {
                self.assign_binder_ids(*l, binder_ids);
                self.assign_binder_ids(*r, binder_ids);
            }
            Formula::Univ(_, _, inner) | Formula::Exist(_, _, inner) | Formula::Comp(_, _, inner) => {
                let id = self.next_binder_id;
                self.next_binder_id += 1;
                binder_ids.insert(root, id);
                self.assign_binder_ids(*inner, binder_ids);
            }
        }
    }

    fn resolve_var_key(var: &Var, env: &[(String, usize)]) -> (String, usize) {
        match var {
            Var::Free(name) => (name.clone(), 0),
            Var::ConstOcc(name, occ) => (format!("{}#{}", name, occ), 0),
            Var::StCanFree(name, occ) => (format!("{}#{}", name, occ), 0),
            Var::Bound(idx) => {
                if let Some(pos) = env.len().checked_sub(1 + *idx) {
                    env[pos].clone()
                } else {
                    (format!("b{}", idx), 0)
                }
            }
            Var::StCanBound(idx, occ) => (format!("b{}#{}", idx, occ), 0),
        }
    }

    fn compute_min_levels(
        &mut self,
        root: usize,
        expected_level: i32,
        env: &mut Vec<(String, usize)>,
        binder_ids: &HashMap<usize, usize>,
    ) {
        let Some(formula) = self.arena.get(root) else {
            return;
        };
        match formula {
            Formula::Atom(atomic) => match atomic {
                Atomic::Eq(v1, v2) | Atomic::QProj1(v1, v2) | Atomic::QProj2(v1, v2) => {
                    self.register_var_req(v1, expected_level, env);
                    self.register_var_req(v2, expected_level, env);
                }
                Atomic::Mem(v1, v2) | Atomic::Lt(v1, v2) => {
                    self.register_var_req(v1, expected_level - 1, env);
                    self.register_var_req(v2, expected_level, env);
                }
                Atomic::QPair(v1, v2, v3) => {
                    self.register_var_req(v1, expected_level, env);
                    self.register_var_req(v2, expected_level, env);
                    self.register_var_req(v3, expected_level, env);
                }
                Atomic::App(z, u, v) => {
                    // z = u(v): d[z] = d[v], d[u] <= d[v] + 1
                    self.register_var_req(z, expected_level - 1, env);
                    self.register_var_req(u, expected_level, env);
                    self.register_var_req(v, expected_level - 1, env);
                }
                Atomic::Lam(z, x, t) => {
                    // z = \x. t: d[t] = d[x], d[z] <= d[x] + 1
                    self.register_var_req(z, expected_level, env);
                    self.register_var_req(x, expected_level - 1, env);
                    self.register_var_req(t, expected_level - 1, env);
                }
            },
            Formula::Neg(inner) => self.compute_min_levels(*inner, expected_level, env, binder_ids),
            Formula::Conj(l, r) | Formula::Disj(l, r) | Formula::Impl(l, r) => {
                self.compute_min_levels(*l, expected_level, env, binder_ids);
                self.compute_min_levels(*r, expected_level, env, binder_ids);
            }
            Formula::Univ(_, var_name, inner)
            | Formula::Exist(_, var_name, inner)
            | Formula::Comp(_, var_name, inner) => {
                let bid = *binder_ids.get(&root).unwrap_or(&0);
                env.push((var_name.clone(), bid));
                self.compute_min_levels(*inner, expected_level, env, binder_ids);
                env.pop();
            }
        }
    }

    fn register_var_req(&mut self, var: &Var, req: i32, env: &[(String, usize)]) {
        let key = Self::resolve_var_key(var, env);
        let current_min = self.min_levels.entry(key).or_insert(req);
        if req < *current_min {
            *current_min = req;
        }
    }

    fn compile_with_env(
        &self,
        root: usize,
        expected_level: i32,
        env: &mut Vec<(String, usize)>,
        binder_ids: &HashMap<usize, usize>,
        susp_fuel: Option<usize>,
    ) -> Comb {
        let Some(formula) = self.arena.get(root) else {
            return Comb::Terminal(format!("INVALID_NODE_{}", root));
        };
        let wrap_susp = |c: Comb| -> Comb {
            match susp_fuel {
                Some(k) => Comb::Susp(k, Box::new(c)),
                None => c,
            }
        };
        match formula {
            Formula::Atom(atomic) => self.compile_atomic(atomic, expected_level, env),
            Formula::Neg(inner) => {
                Comb::Neg.app(self.compile_with_env(*inner, expected_level, env, binder_ids, susp_fuel))
            }
            Formula::Conj(l, r) => Comb::Conj
                .app(self.compile_with_env(*l, expected_level, env, binder_ids, susp_fuel))
                .app(self.compile_with_env(*r, expected_level, env, binder_ids, susp_fuel)),
            Formula::Disj(l, r) => Comb::Disj
                .app(self.compile_with_env(*l, expected_level, env, binder_ids, susp_fuel))
                .app(self.compile_with_env(*r, expected_level, env, binder_ids, susp_fuel)),
            Formula::Impl(l, r) => Comb::Impl
                .app(self.compile_with_env(*l, expected_level, env, binder_ids, susp_fuel))
                .app(self.compile_with_env(*r, expected_level, env, binder_ids, susp_fuel)),
            Formula::Univ(_, var_name, inner) => {
                let bid = *binder_ids.get(&root).unwrap_or(&0);
                let bound_key = format!("__b_{}_{}", bid, var_name);
                env.push((var_name.clone(), bid));
                let inner_comb = self.compile_with_env(*inner, expected_level, env, binder_ids, susp_fuel);
                env.pop();
                let abstracted = inner_comb.abstract_var(&bound_key);
                Comb::Forall.app(wrap_susp(abstracted))
            }
            Formula::Exist(_, var_name, inner) => {
                let bid = *binder_ids.get(&root).unwrap_or(&0);
                let bound_key = format!("__b_{}_{}", bid, var_name);
                env.push((var_name.clone(), bid));
                let inner_comb = self.compile_with_env(*inner, expected_level, env, binder_ids, susp_fuel);
                env.pop();
                let abstracted = inner_comb.abstract_var(&bound_key);
                Comb::Var("Exists".to_string()).app(wrap_susp(abstracted))
            }
            Formula::Comp(_, var_name, inner) => {
                let bid = *binder_ids.get(&root).unwrap_or(&0);
                let bound_key = format!("__b_{}_{}", bid, var_name);
                env.push((var_name.clone(), bid));
                let inner_comb = self.compile_with_env(*inner, expected_level, env, binder_ids, susp_fuel);
                env.pop();
                wrap_susp(inner_comb.abstract_var(&bound_key))
            }
        }
    }

    fn compile_atomic(&self, atomic: &Atomic, expected_level: i32, env: &[(String, usize)]) -> Comb {
        match atomic {
            Atomic::Eq(v1, v2) => {
                let cv1 = self.compile_var(v1, expected_level, env);
                let cv2 = self.compile_var(v2, expected_level, env);
                Comb::Eq.app(cv1).app(cv2)
            }
            Atomic::Mem(v1, v2) => {
                let cv1 = self.compile_var(v1, expected_level - 1, env);
                let cv2 = self.compile_var(v2, expected_level, env);
                Comb::Mem.app(cv1).app(cv2)
            }
            Atomic::Lt(v1, v2) => {
                let cv1 = self.compile_var(v1, expected_level - 1, env);
                let cv2 = self.compile_var(v2, expected_level, env);
                Comb::Var("Lt".to_string()).app(cv1).app(cv2)
            }
            Atomic::QPair(p, x, y) => {
                let cp = self.compile_var(p, expected_level, env);
                let cx = self.compile_var(x, expected_level, env);
                let cy = self.compile_var(y, expected_level, env);
                Comb::Var("QPair".to_string()).app(cp).app(cx).app(cy)
            }
            Atomic::QProj1(x, p) => {
                let cx = self.compile_var(x, expected_level, env);
                let cp = self.compile_var(p, expected_level, env);
                Comb::Var("QProj1".to_string()).app(cx).app(cp)
            }
            Atomic::QProj2(y, p) => {
                let cy = self.compile_var(y, expected_level, env);
                let cp = self.compile_var(p, expected_level, env);
                Comb::Var("QProj2".to_string()).app(cy).app(cp)
            }
            Atomic::App(z, u, v) => {
                let cz = self.compile_var(z, expected_level - 1, env);
                let cu = self.compile_var(u, expected_level, env);
                let cv = self.compile_var(v, expected_level - 1, env);
                Comb::Var("App".to_string()).app(cz).app(cu).app(cv)
            }
            Atomic::Lam(z, x, t) => {
                let cz = self.compile_var(z, expected_level, env);
                let cx = self.compile_var(x, expected_level - 1, env);
                let ct = self.compile_var(t, expected_level - 1, env);
                Comb::Var("Lam".to_string()).app(cz).app(cx).app(ct)
            }
        }
    }

    fn compile_var(&self, var: &Var, expected_level: i32, env: &[(String, usize)]) -> Comb {
        let key = Self::resolve_var_key(var, env);
        let comb_name = if key.1 == 0 {
            key.0.clone()
        } else {
            format!("__b_{}_{}", key.1, key.0)
        };
        let mut comb = Comb::Var(comb_name);

        if let Some(&min_lvl) = self.min_levels.get(&key) {
            if expected_level > min_lvl {
                let diff = expected_level - min_lvl;
                for _ in 0..diff {
                    comb = Comb::T.app(comb);
                }
            }
        }

        comb
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monist_core::ast::{Atomic, Formula, Var};

    #[test]
    fn test_compile_formula() {
        let mut arena = FormulaArena::new();
        let inner = arena.add(Formula::Atom(Atomic::Mem(
            Var::Bound(0),
            Var::Free("y".to_string()),
        )));
        let comp = arena.add(Formula::Comp(0, "x".to_string(), inner));

        let mut compiler = Compiler::new(&arena);
        let result = compiler.compile(comp);

        match result {
            Comb::Limit(_, _, inner) => {
                assert_eq!(
                    *inner,
                    Comb::C.app(Comb::Mem).app(Comb::Var("y".to_string()))
                );
            }
            _ => panic!("Expected Limit wrapper"),
        }
    }

    #[test]
    fn test_t_weaking() {
        let mut arena = FormulaArena::new();
        // Formula: x = y => x in y
        // Left side (x = y) at level 0: x expected at 0, y expected at 0
        // Right side (x in y) at level 0: x expected at -1, y expected at 0
        // x min level = -1, so left side x gets 1 T-operator: T x.
        let eq = arena.add(Formula::Atom(Atomic::Eq(
            Var::Free("x".to_string()),
            Var::Free("y".to_string()),
        )));
        let mem = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("x".to_string()),
            Var::Free("y".to_string()),
        )));
        let impl_form = arena.add(Formula::Impl(eq, mem));

        let mut compiler = Compiler::new(&arena);
        let result = compiler.compile(impl_form);

        match result {
            Comb::Limit(_, _, inner) => {
                let Comb::App(l1, r1) = *inner else { panic!() };
                let Comb::App(impl_op, left_eq) = *l1 else {
                    panic!()
                };
                assert_eq!(*impl_op, Comb::Impl);

                assert_eq!(
                    *left_eq,
                    Comb::Eq
                        .app(Comb::T.app(Comb::Var("x".to_string())))
                        .app(Comb::Var("y".to_string()))
                );

                assert_eq!(
                    *r1,
                    Comb::Mem
                        .app(Comb::Var("x".to_string()))
                        .app(Comb::Var("y".to_string()))
                );
            }
            _ => panic!("Expected Limit wrapper"),
        }
    }

    #[test]
    fn test_open_bound_var_does_not_panic() {
        let mut arena = FormulaArena::new();
        let atom = arena.add(Formula::Atom(Atomic::Eq(Var::Bound(5), Var::Free("y".into()))));
        let mut compiler = Compiler::new(&arena);
        let _ = compiler.compile(atom);
    }

    #[test]
    fn test_no_capture_of_outer_free_variable() {
        // forall x . (x_bound = y) /\ (y in x_free)
        // Outer free variable `x` MUST remain free (`Comb::Var("x")`) and never be captured
        // by the inner binder `forall x`, and no internal `__b_` name may leak.
        let mut arena = FormulaArena::new();
        let eq = arena.add(Formula::Atom(Atomic::Eq(
            Var::Bound(0),
            Var::Free("y".into()),
        )));
        let mem = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free("y".into()),
            Var::Free("x".into()),
        )));
        let conj = arena.add(Formula::Conj(eq, mem));
        let forall = arena.add(Formula::Univ(1, "x".into(), conj));

        let mut compiler = Compiler::new(&arena);
        let compiled = compiler.compile(forall);
        assert!(
            compiled.contains_var("x"),
            "outer free variable x was erroneously captured: {:?}",
            compiled
        );
        let dbg = format!("{:?}", compiled);
        assert!(
            !dbg.contains("__b_"),
            "internal bound variable key leaked into compiled combinator: {}",
            dbg
        );
    }

    #[test]
    fn test_app_and_lam_level_offsets() {
        // (u = v) -> App(z, u, v): in App, u is at expected_level while v/z are at expected_level - 1,
        // so in (u = v) v gets T-weaked once (`T v`).
        let mut arena = FormulaArena::new();
        let eq_uv = arena.add(Formula::Atom(Atomic::Eq(
            Var::Free("u".into()),
            Var::Free("v".into()),
        )));
        let app_zuv = arena.add(Formula::Atom(Atomic::App(
            Var::Free("z".into()),
            Var::Free("u".into()),
            Var::Free("v".into()),
        )));
        let impl_app = arena.add(Formula::Impl(eq_uv, app_zuv));
        let mut compiler = Compiler::new(&arena);
        let res_app = compiler.compile(impl_app);
        let dbg_app = format!("{:?}", res_app);
        assert!(
            dbg_app.contains("App(T, Var(\"v\"))"),
            "expected T-weaking on v for Atomic::App level offset, got: {}",
            dbg_app
        );

        // (z = x) -> Lam(z, x, t): in Lam, z is at expected_level while x/t are at expected_level - 1,
        // so in (z = x) x gets T-weaked once (`T x`).
        let mut arena2 = FormulaArena::new();
        let eq_zx = arena2.add(Formula::Atom(Atomic::Eq(
            Var::Free("z".into()),
            Var::Free("x".into()),
        )));
        let lam_zxt = arena2.add(Formula::Atom(Atomic::Lam(
            Var::Free("z".into()),
            Var::Free("x".into()),
            Var::Free("t".into()),
        )));
        let impl_lam = arena2.add(Formula::Impl(eq_zx, lam_zxt));
        let mut compiler2 = Compiler::new(&arena2);
        let res_lam = compiler2.compile(impl_lam);
        let dbg_lam = format!("{:?}", res_lam);
        assert!(
            dbg_lam.contains("App(T, Var(\"x\"))"),
            "expected T-weaking on x for Atomic::Lam level offset, got: {}",
            dbg_lam
        );
    }

    #[test]
    fn test_compile_with_suspensions_wraps_quantifiers_and_comprehensions() {
        let mut arena = FormulaArena::new();
        let eq = arena.add(Formula::Atom(Atomic::Eq(Var::Bound(0), Var::Bound(0))));
        let univ = arena.add(Formula::Univ(1, "x".into(), eq));
        let mut compiler = Compiler::new(&arena);
        let res = compiler.compile_with_suspensions(univ, 16);
        let dbg = format!("{:?}", res);
        assert!(
            dbg.contains("Susp(16,"),
            "expected Comb::Susp(16, ...) wrapper, got: {}",
            dbg
        );
    }
}
