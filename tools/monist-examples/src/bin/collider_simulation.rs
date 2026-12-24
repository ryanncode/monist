use monist_comb::ast::{GNet, Port, TAG_CON, TAG_DUP, TAG_ERA, TAG_NUM, TAG_OPR};
use monist_comb::backend::{count_active_wire_pairs, WgpuExecutor};
use monist_comb::realizability::{evaluate_gpu_in_pole, CounterNet, PoleConfig};
use std::time::Instant;

fn main() {
    println!("=== Interaction Net Collider & Bounded-Pole Realizability ===");

    let mut net = GNet::new(128);
    let opr_idx = net.alloc_node(Port::new(TAG_NUM, 5), Port::new(TAG_NUM, 0));
    let a_con = net.alloc_node(Port::new(TAG_NUM, 41), Port::new(TAG_ERA, 0));
    let b_dup = net.alloc_node(Port::new(TAG_OPR, opr_idx), Port::new(TAG_ERA, 0));
    let idx1 = net.alloc_node(Port::new(TAG_CON, a_con), Port::new(TAG_ERA, 0));
    let idx2 = net.alloc_node(Port::new(TAG_DUP, b_dup), Port::new(TAG_ERA, 0));
    let _wire = net.alloc_node(Port::new(TAG_DUP, idx1), Port::new(TAG_CON, idx2));

    let executor = WgpuExecutor::new();
    let pole = PoleConfig::new(64, 0);
    let start = Instant::now();
    let (out_net, state, outcome) =
        evaluate_gpu_in_pole(&executor, &net, &CounterNet::InspectOnly, pole);
    let elapsed = start.elapsed();

    let remaining = count_active_wire_pairs(&out_net);
    let step_ratio = state.interactions as f64 / pole.effective_limit().max(1) as f64;

    println!(
        "Backend:               {}",
        if executor.is_gpu_accelerated() {
            "WGPU Hardware GPU"
        } else {
            "Deterministic CPU Mirror"
        }
    );
    println!("Interactions Executed: {}", state.interactions);
    println!("Remaining Active Pairs:{}", remaining);
    println!("Output Numeric Port:   {:?}", out_net.nodes[opr_idx as usize].port2());
    println!("Pole Outcome:          {:?}", outcome);
    println!("Bounded Step Ratio:    {:.4} (budget={})", step_ratio, pole.effective_limit());
    println!("Measured Wall Time:    {:.2?}", elapsed);
}
