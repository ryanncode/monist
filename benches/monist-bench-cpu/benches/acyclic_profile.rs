use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use monist_core::ast::Var;
use monist_core::graph::{GraphArena, ScopedVar};

fn generate_entangled_cycle_graph(size: usize) -> GraphArena {
    let mut arena = GraphArena::new();

    // Create a cycle of 0-weight equality edges over `size` vertices
    for i in 0..size {
        let v1 = ScopedVar(Var::Free(format!("v{}", i)), 0);
        let v2 = ScopedVar(Var::Free(format!("v{}", (i + 1) % size)), 0);
        let u = arena.add_var(v1);
        let v = arena.add_var(v2);
        arena.edges.push((u, v, 0, false));
        arena.edges.push((v, u, 0, false));
    }

    // Add deterministic cross-edges strictly within the existing `size` vertices
    for i in 0..(size * 10) {
        let v1 = ScopedVar(Var::Free(format!("v{}", i % size)), 0);
        let v2 = ScopedVar(Var::Free(format!("v{}", (i + size / 2) % size)), 0);
        let u = arena.add_var(v1);
        let v = arena.add_var(v2);
        arena.edges.push((u, v, 1, false));
    }

    arena
}

fn bench_acyclic_profile(c: &mut Criterion) {
    let mut group = c.benchmark_group("Acyclic Profile");
    group.sample_size(10);
    group.warm_up_time(std::time::Duration::from_millis(500));
    group.measurement_time(std::time::Duration::from_secs(1));

    for size in [100, 1000, 5000, 10000].iter() {
        let base_graph = generate_entangled_cycle_graph(*size);
        group.bench_with_input(BenchmarkId::new("collapse_scc", size), size, |b, _| {
            b.iter_batched(
                || base_graph.clone(),
                |mut graph| {
                    graph.collapse_scc_0_weight();
                    let _ = graph.evaluate_topology();
                },
                BatchSize::LargeInput,
            );
        });
    }

    group.finish();
}

criterion_group!(benches, bench_acyclic_profile);
criterion_main!(benches);
