use crate::budget::ResourceBudget;
use crate::graph::{Edge, GraphArena, ScopedVar};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalResult {
    Success(Vec<(ScopedVar, i32)>),
    NegativeCycle,
    NumericOverflow,
}

pub fn evaluate_clause(edges: &[Edge]) -> EvalResult {
    let mut vertices = Vec::new();
    for edge in edges {
        if !vertices.contains(&edge.source) {
            vertices.push(edge.source.clone());
        }
        if !vertices.contains(&edge.target) {
            vertices.push(edge.target.clone());
        }
    }

    let v_count = vertices.len();
    if v_count == 0 {
        return EvalResult::Success(Vec::new());
    }

    let mut dist: Vec<i64> = vec![0; v_count];
    let get_idx = |v: &ScopedVar| vertices.iter().position(|x| x == v).unwrap();

    let indexed_edges: Vec<(usize, usize, i64)> = edges
        .iter()
        .map(|e| (get_idx(&e.source), get_idx(&e.target), e.weight as i64))
        .collect();

    for _ in 0..(v_count - 1) {
        let mut updated = false;
        for &(u, v, weight) in &indexed_edges {
            if let Some(new_dist) = dist[u].checked_add(weight) {
                if new_dist < dist[v] {
                    dist[v] = new_dist;
                    updated = true;
                }
            } else {
                return EvalResult::NumericOverflow;
            }
        }
        if !updated {
            break;
        }
    }

    for &(u, v, weight) in &indexed_edges {
        if let Some(new_dist) = dist[u].checked_add(weight) {
            if new_dist < dist[v] {
                return EvalResult::NegativeCycle;
            }
        } else {
            return EvalResult::NumericOverflow;
        }
    }

    let mut final_dist = Vec::with_capacity(vertices.len());
    for (v, d) in vertices.into_iter().zip(dist.into_iter()) {
        match i32::try_from(d) {
            Ok(d32) => final_dist.push((v, d32)),
            Err(_) => return EvalResult::NumericOverflow,
        }
    }
    EvalResult::Success(final_dist)
}

#[derive(Debug, Clone)]
pub struct ExecutionLimits {
    pub max_k_iterations: usize,
    pub mcm: f64,
}

impl ExecutionLimits {
    pub fn compute_for_graph(graph: &GraphArena) -> Option<Self> {
        Self::compute_for_graph_with_budget(graph, &ResourceBudget::default())
    }

    /// Computes Karp's Minimum Cycle Mean (MCM) decomposed across general directed SCCs,
    /// skipping acyclic singletons (zero DP allocation) and enforcing `budget.max_mcm_vertices`
    /// per SCC so O(V^2) DP matrices cannot OOM on large graphs.
    pub fn compute_for_graph_with_budget(
        graph: &GraphArena,
        budget: &ResourceBudget,
    ) -> Option<Self> {
        let n = graph.vars.len();
        if n == 0 {
            return None;
        }

        const INF: i64 = i64::MAX / 2;

        let sccs = graph.tarjan_scc_all_edges();
        let mut comp_of = vec![0usize; n];
        for (cid, scc) in sccs.iter().enumerate() {
            for &v in scc {
                comp_of[v] = cid;
            }
        }

        let mut scc_edges: Vec<Vec<(usize, usize, i32)>> = vec![Vec::new(); sccs.len()];
        for &(u, v, w, _) in &graph.edges {
            if comp_of[u] == comp_of[v] {
                scc_edges[comp_of[u]].push((u, v, w));
            }
        }

        let mut best_num: i128 = 0;
        let mut best_den: i128 = 1;
        let mut has_cycle = false;

        for (cid, scc) in sccs.iter().enumerate() {
            let internal_edges = &scc_edges[cid];
            if internal_edges.is_empty() {
                continue;
            }
            let k_n = scc.len();
            if k_n > budget.max_mcm_vertices {
                return None;
            }

            let mut local_idx: HashMap<usize, usize> = HashMap::with_capacity(k_n);
            for (li, &gv) in scc.iter().enumerate() {
                local_idx.insert(gv, li);
            }
            let mapped_edges: Vec<(usize, usize, i64)> = internal_edges
                .iter()
                .map(|&(u, v, w)| (local_idx[&u], local_idx[&v], w as i64))
                .collect();

            // Karp's DP restricted strictly to this non-trivial SCC
            let mut dp = vec![vec![INF; k_n]; k_n + 1];
            for v in 0..k_n {
                dp[0][v] = 0;
            }

            for step in 1..=k_n {
                for &(u, v, w) in &mapped_edges {
                    if dp[step - 1][u] == INF {
                        continue;
                    }
                    if let Some(new_dist) = dp[step - 1][u].checked_add(w) {
                        if new_dist < dp[step][v] {
                            dp[step][v] = new_dist;
                        }
                    } else {
                        return None; // numeric overflow
                    }
                }
            }

            for v in 0..k_n {
                if dp[k_n][v] == INF {
                    continue;
                }
                let mut max_num: i128 = 0;
                let mut max_den: i128 = 1;
                let mut has_v_ratio = false;
                for step in 0..k_n {
                    if dp[step][v] == INF {
                        continue;
                    }
                    let num = (dp[k_n][v] as i128) - (dp[step][v] as i128);
                    let den = (k_n - step) as i128;
                    if !has_v_ratio || num * max_den > max_num * den {
                        max_num = num;
                        max_den = den;
                        has_v_ratio = true;
                    }
                }
                if has_v_ratio && (!has_cycle || max_num * best_den < best_num * max_den) {
                    best_num = max_num;
                    best_den = max_den;
                    has_cycle = true;
                }
            }
        }

        let mcm = if has_cycle {
            best_num as f64 / best_den as f64
        } else {
            0.0
        };

        // K-Iteration based on Pigeonhole Principle (exact integer sign comparison)
        let max_iterations = if has_cycle && best_num < 0 {
            // Negative cycle indicates Extensionality Collision, halt early.
            0
        } else {
            // Safe geometric limits
            n * 2
        };

        Some(ExecutionLimits {
            max_k_iterations: max_iterations,
            mcm,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Var;

    #[test]
    fn test_evaluate_clause_i32_overflow_returns_numeric_overflow() {
        let v0 = ScopedVar(Var::Free("a".into()), 0);
        let v1 = ScopedVar(Var::Free("b".into()), 0);
        let v2 = ScopedVar(Var::Free("c".into()), 0);
        let edges = vec![
            Edge {
                source: v0,
                target: v1.clone(),
                weight: i32::MIN + 1,
                in_comp: false,
            },
            Edge {
                source: v1,
                target: v2,
                weight: -10,
                in_comp: false,
            },
        ];
        assert_eq!(evaluate_clause(&edges), EvalResult::NumericOverflow);
    }

    #[test]
    fn test_exact_i128_mcm_sign_for_near_zero_and_large_cycles() {
        // 3-cycle with total weight -1 => exact MCM = -1/3 < 0 => max_k_iterations = 0
        let mut neg_graph = GraphArena::new();
        let a = neg_graph.add_var(ScopedVar(Var::Free("a".into()), 0));
        let b = neg_graph.add_var(ScopedVar(Var::Free("b".into()), 0));
        let c = neg_graph.add_var(ScopedVar(Var::Free("c".into()), 0));
        neg_graph.edges.push((a, b, 0, false));
        neg_graph.edges.push((b, c, 0, false));
        neg_graph.edges.push((c, a, -1, false));
        let lim_neg = ExecutionLimits::compute_for_graph(&neg_graph).unwrap();
        assert_eq!(lim_neg.max_k_iterations, 0);
        assert!(lim_neg.mcm < 0.0);

        // 3-cycle with total weight +1 => exact MCM = +1/3 > 0 => max_k_iterations = 6
        let mut pos_graph = GraphArena::new();
        let a = pos_graph.add_var(ScopedVar(Var::Free("a".into()), 0));
        let b = pos_graph.add_var(ScopedVar(Var::Free("b".into()), 0));
        let c = pos_graph.add_var(ScopedVar(Var::Free("c".into()), 0));
        pos_graph.edges.push((a, b, 0, false));
        pos_graph.edges.push((b, c, 0, false));
        pos_graph.edges.push((c, a, 1, false));
        let lim_pos = ExecutionLimits::compute_for_graph(&pos_graph).unwrap();
        assert_eq!(lim_pos.max_k_iterations, 6);
        assert!(lim_pos.mcm > 0.0);

        // Large-weight positive cycle near i32::MAX
        let mut big_graph = GraphArena::new();
        let x = big_graph.add_var(ScopedVar(Var::Free("x".into()), 0));
        big_graph.edges.push((x, x, 2_000_000, false));
        let lim_big = ExecutionLimits::compute_for_graph(&big_graph).unwrap();
        assert_eq!(lim_big.max_k_iterations, 2);
        assert!((lim_big.mcm - 2_000_000.0).abs() < 1e-6);
    }

    #[test]
    fn test_scc_scoped_mcm_scales_on_many_small_sccs_and_enforces_vertex_cap() {
        // 400 disjoint 3-node SCCs = 1200 total vertices (would exceed 512 global cap,
        // but each SCC has only 3 vertices so SCC-scoped MCM succeeds rapidly).
        let mut g = GraphArena::new();
        for c in 0..400usize {
            let a = g.add_var(ScopedVar(Var::Free(format!("a{}", c)), 0));
            let b = g.add_var(ScopedVar(Var::Free(format!("b{}", c)), 0));
            let d = g.add_var(ScopedVar(Var::Free(format!("d{}", c)), 0));
            g.edges.push((a, b, 1, false));
            g.edges.push((b, d, 1, false));
            // Make component 250 carry a negative cycle (total weight -1 => MCM = -1/3)
            let w_back = if c == 250 { -3 } else { 1 };
            g.edges.push((d, a, w_back, false));
        }
        let lim = ExecutionLimits::compute_for_graph(&g).expect("SCC-scoped MCM must succeed");
        assert_eq!(lim.max_k_iterations, 0);
        assert!((lim.mcm - (-1.0 / 3.0)).abs() < 1e-6);

        // Single 8-node cyclic SCC with max_mcm_vertices = 4 must safely return None without OOM
        let mut ring = GraphArena::new();
        let nodes: Vec<usize> = (0..8)
            .map(|i| ring.add_var(ScopedVar(Var::Free(format!("r{}", i)), 0)))
            .collect();
        for i in 0..8 {
            ring.edges.push((nodes[i], nodes[(i + 1) % 8], 1, false));
        }
        let mut tight_budget = ResourceBudget::default();
        tight_budget.max_mcm_vertices = 4;
        assert!(ExecutionLimits::compute_for_graph_with_budget(&ring, &tight_budget).is_none());
        tight_budget.max_mcm_vertices = 8;
        let ring_lim = ExecutionLimits::compute_for_graph_with_budget(&ring, &tight_budget)
            .expect("SCC within cap must succeed");
        assert!((ring_lim.mcm - 1.0).abs() < 1e-6);
    }
}
