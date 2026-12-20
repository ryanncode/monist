use crate::ast::{GNet, Port, TAG_CON, TAG_ERA};
use crate::backend::{count_active_wire_pairs, GpuState, WgpuExecutor};
use monist_core::eval::ExecutionLimits;

/// Resource-bounded pole specification (1-to-1 parity with Lean `UntypedComb.PoleConfig`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoleConfig {
    pub max_steps: usize,
    pub sc_depth: usize,
}

impl PoleConfig {
    pub fn new(max_steps: usize, sc_depth: usize) -> Self {
        Self {
            max_steps,
            sc_depth,
        }
    }

    /// Constructs a bounded pole directly from Karp MCM `ExecutionLimits`.
    pub fn from_execution_limits(limits: &ExecutionLimits, sc_depth: usize) -> Self {
        Self {
            max_steps: limits.max_k_iterations,
            sc_depth,
        }
    }

    /// Constructs a bounded pole directly from a `GraphArena` (1-to-1 parity with
    /// Lean `PoleConfig.fromDAG`: negative MCM => `0`, acyclic/non-negative => `2 * V`).
    pub fn from_graph(graph: &monist_core::graph::GraphArena, sc_depth: usize) -> Self {
        match ExecutionLimits::compute_for_graph(graph) {
            Some(limits) => Self::from_execution_limits(&limits, sc_depth),
            None => Self {
                max_steps: graph.vars.len().max(1) * 2,
                sc_depth,
            },
        }
    }

    /// Effective step budget mirroring Buss's Σ_1^b depth shift in `GNet::reduce`
    /// and Lean's `PoleConfig.effectiveLimit`.
    pub fn effective_limit(self) -> usize {
        if self.sc_depth > 0 {
            self.max_steps >> (self.sc_depth.min(31))
        } else {
            self.max_steps
        }
    }
}

/// Convergence / halt classification (1-to-1 parity with Lean `UntypedComb.PoleOutcome`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoleOutcome {
    ConvergedNormalForm {
        steps: usize,
    },
    StepBudgetExceeded {
        steps: usize,
        remaining_redexes: usize,
    },
    ScCutExceeded {
        steps: usize,
        sc_depth: usize,
    },
    NegativeCycleRegress,
    ResourceExhausted,
}

impl PoleOutcome {
    pub fn in_pole(self) -> bool {
        matches!(self, PoleOutcome::ConvergedNormalForm { .. })
    }
}

/// Counter-net environment coupled to an untyped `GNet` during interactive
/// realizability testing (`⟨N | E⟩ ∈ ⫫_K`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterNet {
    /// Inspect the closed net as-is without injecting additional wires.
    InspectOnly,
    /// Couple a given port to an erasure node (`TAG_ERA`), testing safe garbage collection.
    ErasePort(Port),
    /// Couple two ports directly into an active wire / redex slot (`p1 -- p2`).
    CouplePorts(Port, Port),
}

/// Applies a `CounterNet` test context onto a cloned `GNet` for `GNet::reduce`
/// (redex-queue semantics) or WGPU/CPU wire-slot semantics.
pub fn couple_for_cpu_redex(net: &GNet, counter: &CounterNet) -> GNet {
    let mut coupled = net.clone();
    match *counter {
        CounterNet::InspectOnly => {}
        CounterNet::ErasePort(p) => {
            coupled.link(p, Port::new(TAG_ERA, 0));
        }
        CounterNet::CouplePorts(p1, p2) => {
            coupled.link(p1, p2);
        }
    }
    coupled
}

/// Applies a `CounterNet` test context onto a cloned `GNet` for WGPU / CPU-mirror
/// wire-slot execution (`reduce.wgsl`).
pub fn couple_for_wire_arena(net: &GNet, counter: &CounterNet) -> Result<GNet, PoleOutcome> {
    let mut coupled = net.clone();
    match *counter {
        CounterNet::InspectOnly => Ok(coupled),
        CounterNet::ErasePort(p) => {
            if coupled.free_list.is_empty() {
                return Err(PoleOutcome::ResourceExhausted);
            }
            let _ = coupled.alloc_node(p, Port::new(TAG_ERA, 0));
            Ok(coupled)
        }
        CounterNet::CouplePorts(p1, p2) => {
            if coupled.free_list.is_empty() {
                return Err(PoleOutcome::ResourceExhausted);
            }
            let _ = coupled.alloc_node(p1, p2);
            Ok(coupled)
        }
    }
}

/// Evaluates a `GNet` coupled with `counter` under bounded-pole CPU redex reduction (`GNet::reduce`).
pub fn evaluate_gnet_in_pole(
    net: &GNet,
    counter: &CounterNet,
    pole: PoleConfig,
) -> (GNet, PoleOutcome) {
    let mut coupled = couple_for_cpu_redex(net, counter);
    if pole.max_steps == 0 {
        return (coupled, PoleOutcome::NegativeCycleRegress);
    }

    match coupled.reduce(pole.max_steps, pole.sc_depth) {
        Ok(steps) => (coupled, PoleOutcome::ConvergedNormalForm { steps }),
        Err(msg) if msg.starts_with("SC_CUT_HALT") => (
            coupled,
            PoleOutcome::ScCutExceeded {
                steps: pole.effective_limit(),
                sc_depth: pole.sc_depth,
            },
        ),
        Err(msg) if msg.starts_with("K_ITERATION_HALT") => {
            let remaining = coupled.redexes.len();
            (
                coupled,
                PoleOutcome::StepBudgetExceeded {
                    steps: pole.effective_limit(),
                    remaining_redexes: remaining,
                },
            )
        }
        Err(_) => (coupled, PoleOutcome::ResourceExhausted),
    }
}

/// Classifies the post-execution WGPU / CPU-mirror state against a bounded `PoleConfig`.
pub fn classify_gpu_outcome(out_net: &GNet, state: &GpuState, pole: PoleConfig) -> PoleOutcome {
    if pole.max_steps == 0 {
        return PoleOutcome::NegativeCycleRegress;
    }
    let steps = state.interactions as usize;
    let remaining = count_active_wire_pairs(out_net);
    let limit = pole.effective_limit();

    if steps > limit || (remaining > 0 && steps >= limit) {
        if pole.sc_depth > 0 {
            PoleOutcome::ScCutExceeded {
                steps,
                sc_depth: pole.sc_depth,
            }
        } else {
            PoleOutcome::StepBudgetExceeded {
                steps,
                remaining_redexes: remaining,
            }
        }
    } else if remaining > 0 {
        PoleOutcome::StepBudgetExceeded {
            steps,
            remaining_redexes: remaining,
        }
    } else {
        PoleOutcome::ConvergedNormalForm { steps }
    }
}

/// Evaluates a `GNet` coupled with `counter` on the WGPU executor (or CPU mirror)
/// and returns the reduced net, raw `GpuState`, and certified `PoleOutcome`.
pub fn evaluate_gpu_in_pole(
    executor: &WgpuExecutor,
    net: &GNet,
    counter: &CounterNet,
    pole: PoleConfig,
) -> (GNet, GpuState, PoleOutcome) {
    let coupled = match couple_for_wire_arena(net, counter) {
        Ok(c) => c,
        Err(outcome) => {
            let empty_state = GpuState {
                active_nodes: 0,
                interactions: 0,
                free_list_head: net.free_list.len() as u32,
                _padding: 0,
            };
            return (net.clone(), empty_state, outcome);
        }
    };

    if pole.max_steps == 0 {
        let halted_state = GpuState {
            active_nodes: coupled.nodes.len().saturating_sub(coupled.free_list.len()) as u32,
            interactions: 0,
            free_list_head: coupled.free_list.len() as u32,
            _padding: 0,
        };
        return (coupled, halted_state, PoleOutcome::NegativeCycleRegress);
    }

    let (out_net, state) = executor.execute(&coupled);
    let outcome = classify_gpu_outcome(&out_net, &state, pole);
    (out_net, state, outcome)
}

/// Checks whether `net` satisfies every counter-net test in `suite` inside `pole`
/// (`∀ E ∈ suite, ⟨net | E⟩ ∈ ⫫_pole`) using the WGPU executor.
pub fn realizes_gpu_suite(
    executor: &WgpuExecutor,
    net: &GNet,
    suite: &[CounterNet],
    pole: PoleConfig,
) -> bool {
    suite
        .iter()
        .all(|counter| evaluate_gpu_in_pole(executor, net, counter, pole).2.in_pole())
}

/// Helper to build a single active pair redex `(CON -- CON)` for realizability testing.
pub fn make_annihilation_net(capacity: usize, payload_a: u32, payload_b: u32) -> (GNet, Port, Port) {
    let mut net = GNet::new(capacity);
    let n1 = net.alloc_node(
        Port::new(crate::ast::TAG_NUM, payload_a),
        Port::new(TAG_ERA, 0),
    );
    let n2 = net.alloc_node(
        Port::new(crate::ast::TAG_NUM, payload_b),
        Port::new(TAG_ERA, 0),
    );
    (net, Port::new(TAG_CON, n1), Port::new(TAG_CON, n2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{TAG_DUP, TAG_NUM};
    use monist_core::ast::{Atomic, Formula, FormulaArena, Var};
    use monist_core::budget::ResourceBudget;
    use monist_core::graph::{EvalConfig, GraphArena};

    #[test]
    fn test_negative_mcm_execution_limits_produce_negative_cycle_regress() {
        let mut arena = FormulaArena::new();
        let x = Var::Free("x".to_string());
        let root = arena.add(Formula::Atom(Atomic::Mem(x.clone(), x)));
        let graph = GraphArena::from_formula(
            &arena,
            root,
            &EvalConfig::strict(),
            &ResourceBudget::default(),
        )
        .unwrap();
        let limits = ExecutionLimits::compute_for_graph(&graph).expect("self-mem graph has cycle");
        let pole = PoleConfig::from_execution_limits(&limits, 0);
        assert_eq!(pole.max_steps, 0);
        assert_eq!(PoleConfig::from_graph(&graph, 0).max_steps, 0);

        let (net, p1, p2) = make_annihilation_net(32, 1, 2);
        let (_, outcome) = evaluate_gnet_in_pole(&net, &CounterNet::CouplePorts(p1, p2), pole);
        assert_eq!(outcome, PoleOutcome::NegativeCycleRegress);
        assert!(!outcome.in_pole());
    }

    #[test]
    fn test_bounded_pole_convergence_and_budget_enforcement_cpu() {
        let (net, p1, p2) = make_annihilation_net(32, 10, 20);
        let pole_ok = PoleConfig::new(8, 0);
        let (_, outcome_ok) =
            evaluate_gnet_in_pole(&net, &CounterNet::CouplePorts(p1, p2), pole_ok);
        assert_eq!(outcome_ok, PoleOutcome::ConvergedNormalForm { steps: 1 });
        assert!(outcome_ok.in_pole());

        // Tight budget on 2-step reduction (commutation + nested annihilation)
        let mut net2 = GNet::new(64);
        let a_con = net2.alloc_node(Port::new(TAG_NUM, 1), Port::new(TAG_ERA, 0));
        let b_dup = net2.alloc_node(Port::new(TAG_NUM, 2), Port::new(TAG_ERA, 0));
        let dup = net2.alloc_node(Port::new(TAG_CON, a_con), Port::new(TAG_ERA, 0));
        let con = net2.alloc_node(Port::new(TAG_DUP, b_dup), Port::new(TAG_ERA, 0));
        let counter = CounterNet::CouplePorts(Port::new(TAG_DUP, dup), Port::new(TAG_CON, con));

        let (_, tight_out) = evaluate_gnet_in_pole(&net2, &counter, PoleConfig::new(1, 0));
        assert!(matches!(tight_out, PoleOutcome::StepBudgetExceeded { .. }));
        assert!(!tight_out.in_pole());

        let (_, sc_out) = evaluate_gnet_in_pole(&net2, &counter, PoleConfig::new(2, 1));
        assert!(matches!(sc_out, PoleOutcome::ScCutExceeded { sc_depth: 1, .. }));
        assert!(!sc_out.in_pole());
    }

    #[test]
    fn test_erase_counter_net_converges_in_pole() {
        let (net, p1, _) = make_annihilation_net(32, 99, 100);
        let pole = PoleConfig::new(10, 0);
        let (_, outcome) = evaluate_gnet_in_pole(&net, &CounterNet::ErasePort(p1), pole);
        assert_eq!(outcome, PoleOutcome::ConvergedNormalForm { steps: 0 });
        assert!(outcome.in_pole());
    }
}
