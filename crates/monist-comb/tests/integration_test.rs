use monist_comb::ast::{GNet, Node, Port, TAG_CON, TAG_DUP, TAG_ERA, TAG_NUM, TAG_OPR};
use monist_comb::backend::WgpuExecutor;
use monist_comb::ir::Comb;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_translation_and_execution() {
        let comb = Comb::I;

        // Convert to GNet
        let gnet = GNet::from_comb(&comb, 1024);

        let executor = WgpuExecutor::new();
        let (_, state) = executor.execute(&gnet);

        // Assert execution happened and memory was active
        assert!(state.active_nodes > 0);
    }

    #[test]
    fn test_numeric_primitives() {
        // Test OPR + NUM rewrite rule
        let mut gnet = GNet::new(100);

        // OPR node
        let opr_idx = gnet.alloc_node(Port::new(TAG_NUM, 5), Port::new(TAG_NUM, 0));
        // Wire connecting OPR main port to NUM port
        let _wire_idx = gnet.alloc_node(Port::new(TAG_OPR, opr_idx), Port::new(TAG_NUM, 10));

        // Trigger execution
        let executor = WgpuExecutor::new();
        let (out_net, state) = executor.execute(&gnet);

        // It should have performed at least 1 interaction
        assert!(state.interactions > 0);

        // The OPR node should be erased
        assert_eq!(out_net.nodes[opr_idx as usize].port1().tag(), TAG_ERA);
        // And the result should be updated with dummy math (num_val + 1 = 10 + 1 = 11)
        assert_eq!(out_net.nodes[opr_idx as usize].port2().tag(), TAG_NUM);
        assert_eq!(out_net.nodes[opr_idx as usize].port2().val(), 11);
    }

    #[test]
    fn test_cycle_garbage_collection() {
        // Test cyclic memory reclamation
        let mut gnet = GNet::new(100);

        // Allocate a node and manually make it point to itself
        // ( simulating a disconnected cyclic loop )
        let cycle_idx = gnet.alloc_node(Port(0), Port(0));
        gnet.nodes[cycle_idx as usize] =
            Node::new(Port::new(TAG_CON, cycle_idx), Port::new(TAG_CON, cycle_idx));

        let executor = WgpuExecutor::new();
        let (out_net, _state) = executor.execute(&gnet);

        // The GC pass should have detected the self-loop and erased it
        assert_eq!(out_net.nodes[cycle_idx as usize].port1().tag(), TAG_ERA);
        assert_eq!(out_net.nodes[cycle_idx as usize].port2().tag(), TAG_ERA);
    }

    /// Adversarial commutation wire-preservation test (verified on BOTH CPU fallback and WGPU/Metal):
    ///
    /// Wire: (DUP idx1) -- (CON idx2)
    ///   idx1 (DUP) aux ports: (CON a_con, ERA)  where a_con = (NUM 41, ERA)
    ///   idx2 (CON) aux ports: (DUP b_dup, ERA)  where b_dup = (OPR opr_idx, ERA)
    ///
    /// Correct 2-SIC commutation rewires:
    ///   CON n1 -- CON a_con  => annihilates => VAR v11 -- NUM 41
    ///   DUP n3 -- DUP b_dup  => annihilates => VAR v11 -- OPR opr_idx
    ///   TAG_VAR deposit joins NUM 41 and OPR opr_idx => OPR produces NUM 42!
    #[test]
    fn test_commutation_preserves_auxiliary_wires_gpu_and_cpu() {
        let mut gnet = GNet::new(128);

        let opr_idx = gnet.alloc_node(Port::new(TAG_NUM, 0), Port::new(TAG_NUM, 0));
        let a_con = gnet.alloc_node(Port::new(TAG_NUM, 41), Port::new(TAG_ERA, 0));
        let b_dup = gnet.alloc_node(Port::new(TAG_OPR, opr_idx), Port::new(TAG_ERA, 0));

        let idx1 = gnet.alloc_node(Port::new(TAG_CON, a_con), Port::new(TAG_ERA, 0));
        let idx2 = gnet.alloc_node(Port::new(TAG_DUP, b_dup), Port::new(TAG_ERA, 0));
        let _active_wire = gnet.alloc_node(Port::new(TAG_DUP, idx1), Port::new(TAG_CON, idx2));

        // 1. Deterministic CPU mirror
        let (cpu_net, cpu_state) = WgpuExecutor::execute_cpu_fallback(&gnet);
        assert!(cpu_state.interactions >= 5, "expected commutation + annihilations + deposits + OPR");
        assert_eq!(
            cpu_net.nodes[opr_idx as usize].port2(),
            Port::new(TAG_NUM, 42),
            "CPU fallback commutation dropped auxiliary wires"
        );

        // 2. Live WGPU / Apple Metal execution (or CPU fallback when headless)
        let executor = WgpuExecutor::new();
        let (gpu_net, gpu_state) = executor.execute(&gnet);
        assert!(gpu_state.interactions >= 5);
        assert_eq!(
            gpu_net.nodes[opr_idx as usize].port2(),
            Port::new(TAG_NUM, 42),
            "WGPU reduce.wgsl commutation dropped auxiliary wires"
        );
    }

    #[test]
    fn test_era_propagates_to_nested_children_gpu_and_cpu() {
        let mut gnet = GNet::new(64);
        let child = gnet.alloc_node(Port::new(TAG_NUM, 7), Port::new(TAG_NUM, 8));
        let parent = gnet.alloc_node(Port::new(TAG_CON, child), Port::new(TAG_ERA, 0));
        let _wire = gnet.alloc_node(Port::new(TAG_CON, parent), Port::new(TAG_ERA, 0));

        let (cpu_net, _) = WgpuExecutor::execute_cpu_fallback(&gnet);
        assert_eq!(cpu_net.nodes[child as usize].port1().tag(), TAG_ERA);
        assert_eq!(cpu_net.nodes[child as usize].port2().tag(), TAG_ERA);

        let executor = WgpuExecutor::new();
        let (gpu_net, _) = executor.execute(&gnet);
        assert_eq!(gpu_net.nodes[child as usize].port1().tag(), TAG_ERA);
        assert_eq!(gpu_net.nodes[child as usize].port2().tag(), TAG_ERA);
    }
}
