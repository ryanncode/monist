use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion};
use monist_comb::ast::{GNet, Port, TAG_CON, TAG_NUM};
use monist_core::ast::{Atomic, Formula, FormulaArena, Var};
use monist_core::budget::ResourceBudget;
use monist_core::graph::{EvalConfig, GraphArena};

fn build_stratification_chain(len: usize) -> (FormulaArena, usize) {
    let mut arena = FormulaArena::new();
    let mut acc = arena.add(Formula::Atom(Atomic::Mem(
        Var::Free("v0".to_string()),
        Var::Free("v1".to_string()),
    )));
    for i in 1..len {
        let step = arena.add(Formula::Atom(Atomic::Mem(
            Var::Free(format!("v{}", i)),
            Var::Free(format!("v{}", i + 1)),
        )));
        acc = arena.add(Formula::Conj(acc, step));
    }
    (arena, acc)
}

fn bench_gnet_and_topology(c: &mut Criterion) {
    let mut group = c.benchmark_group("Interaction-Net & Topology Throughput");
    group.sample_size(10);
    group.warm_up_time(std::time::Duration::from_millis(300));
    group.measurement_time(std::time::Duration::from_secs(1));

    for size in [64usize, 256, 512].iter() {
        group.bench_with_input(BenchmarkId::new("gnet_annihilation_pairs", size), size, |b, &size| {
            b.iter(|| {
                let mut net = GNet::new(size * 4 + 16);
                for i in 0..size {
                    let v1 = net.alloc_var();
                    let v2 = net.alloc_var();
                    let n1 = net.alloc_node(Port::new(0, v1), Port::new(0, v2));
                    let n2 = net.alloc_node(Port::new(TAG_NUM, i as u32), Port::new(TAG_NUM, (i + 1) as u32));
                    net.link(Port::new(TAG_CON, n1), Port::new(TAG_CON, n2));
                }
                let iters = net.reduce(size * 2, 0).expect("reduction must succeed");
                black_box(iters);
            });
        });

        group.bench_with_input(BenchmarkId::new("topology_chain_eval", size), size, |b, &size| {
            let (arena, root) = build_stratification_chain(size);
            let budget = ResourceBudget::default();
            let cfg = EvalConfig::strict();
            b.iter(|| {
                let mut g = GraphArena::from_formula(&arena, root, &cfg, &budget).unwrap();
                let res = g.evaluate_topology().expect("chain must stratify");
                black_box(res.0.len());
            });
        });
    }

    group.finish();
}

criterion_group!(benches, bench_gnet_and_topology);
criterion_main!(benches);
