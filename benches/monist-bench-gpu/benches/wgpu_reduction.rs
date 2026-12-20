use criterion::{Criterion, criterion_group, criterion_main};
use monist_comb::ast::{GNet, Port, TAG_NUM, TAG_OPR};
use monist_comb::backend::WgpuExecutor;

fn build_redex_net(pairs: usize) -> GNet {
    let mut gnet = GNet::new(pairs * 4 + 16);
    for i in 0..pairs {
        let opr_idx = gnet.alloc_node(Port::new(TAG_NUM, i as u32), Port::new(TAG_NUM, 0));
        let _wire = gnet.alloc_node(Port::new(TAG_OPR, opr_idx), Port::new(TAG_NUM, i as u32));
    }
    gnet
}

fn bench_wgpu_reduction(c: &mut Criterion) {
    let executor = WgpuExecutor::new();
    let net = build_redex_net(256);

    c.bench_function("wgpu_executor_256_redexes", |b| {
        b.iter(|| {
            let (_out, state) = executor.execute(&net);
            assert!(state.interactions >= 256);
        });
    });
}

criterion_group!(benches, bench_wgpu_reduction);
criterion_main!(benches);
