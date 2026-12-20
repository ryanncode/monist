use monist_comb::ast::GNet;
use monist_comb::backend::{count_active_wire_pairs, GpuState};
use monist_comb::realizability::{classify_gpu_outcome, PoleConfig, PoleOutcome};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgpuTelemetry {
    pub interactions: u64,
    pub reductions: u64,
    pub execution_time: Duration,
    pub remaining_active_pairs: usize,
    pub halt_reason: PoleOutcome,
    pub successful: bool,
}

pub struct TelemetryParser;

impl TelemetryParser {
    /// Parses genuine post-execution convergence telemetry from the reduced `GNet`,
    /// `GpuState`, and bounded `PoleConfig` rather than assuming unconditional success.
    pub fn parse_output(
        out_net: &GNet,
        state: &GpuState,
        pole: PoleConfig,
        time: Duration,
    ) -> WgpuTelemetry {
        let remaining_active_pairs = count_active_wire_pairs(out_net);
        let halt_reason = classify_gpu_outcome(out_net, state, pole);
        WgpuTelemetry {
            interactions: state.interactions as u64,
            reductions: state.interactions as u64,
            execution_time: time,
            remaining_active_pairs,
            halt_reason,
            successful: halt_reason.in_pole(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use monist_comb::ast::{Port, TAG_CON, TAG_ERA, TAG_NUM};
    use monist_comb::backend::WgpuExecutor;

    #[test]
    fn test_telemetry_reports_genuine_convergence_and_halt_reasons() {
        let mut gnet = GNet::new(32);
        let n1 = gnet.alloc_node(Port::new(TAG_NUM, 7), Port::new(TAG_ERA, 0));
        let n2 = gnet.alloc_node(Port::new(TAG_NUM, 9), Port::new(TAG_ERA, 0));
        let _wire = gnet.alloc_node(Port::new(TAG_CON, n1), Port::new(TAG_CON, n2));

        let (out_net, state) = WgpuExecutor::execute_cpu_fallback(&gnet);

        let ok_tel = TelemetryParser::parse_output(
            &out_net,
            &state,
            PoleConfig::new(16, 0),
            Duration::from_millis(1),
        );
        assert!(ok_tel.successful);
        assert_eq!(ok_tel.remaining_active_pairs, 0);
        assert!(matches!(
            ok_tel.halt_reason,
            PoleOutcome::ConvergedNormalForm { steps } if steps >= 1
        ));

        let neg_tel = TelemetryParser::parse_output(
            &out_net,
            &state,
            PoleConfig::new(0, 0),
            Duration::from_millis(1),
        );
        assert!(!neg_tel.successful);
        assert_eq!(neg_tel.halt_reason, PoleOutcome::NegativeCycleRegress);

        // Unreduced active pair in arena must NOT report successful = true
        let unreduced_state = GpuState {
            active_nodes: 3,
            interactions: 0,
            free_list_head: gnet.free_list.len() as u32,
            _padding: 0,
        };
        let stuck_tel = TelemetryParser::parse_output(
            &gnet,
            &unreduced_state,
            PoleConfig::new(16, 0),
            Duration::from_millis(1),
        );
        assert!(!stuck_tel.successful);
        assert_eq!(stuck_tel.remaining_active_pairs, 1);
        assert!(matches!(
            stuck_tel.halt_reason,
            PoleOutcome::StepBudgetExceeded {
                remaining_redexes: 1,
                ..
            }
        ));
    }
}
