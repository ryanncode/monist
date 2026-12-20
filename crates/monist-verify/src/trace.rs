/// Safe prototype tracker modeling word-aligned memory operation logs
/// (`memcpyopt` / `ipsccp`) without performing unaligned raw pointer dereferences.
pub struct IntrinsicTracker {
    pub ops: Vec<MemoryOp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryOp {
    MemCpyOpt {
        src: usize,
        dest: usize,
        len: usize,
        promoted_words: usize,
    },
    IpSccp {
        ptr: usize,
        value: u64,
    },
}

impl IntrinsicTracker {
    pub fn new() -> Self {
        Self { ops: Vec::new() }
    }

    /// Records a 64-bit word-promoted copy range cleanly using integer addresses
    /// (zero `unsafe` pointer arithmetic).
    pub fn track_memcpyopt(&mut self, src: *const u8, dest: *mut u8, len: usize) {
        let promoted_words = len / std::mem::size_of::<u64>();
        self.ops.push(MemoryOp::MemCpyOpt {
            src: src as usize,
            dest: dest as usize,
            len,
            promoted_words,
        });
    }

    /// Records a constant-propagation store into a tracked 64-bit slot.
    pub fn track_ipsccp(&mut self, ptr: *mut u64, value: u64) {
        self.ops.push(MemoryOp::IpSccp {
            ptr: ptr as usize,
            value,
        });
    }
}

impl Default for IntrinsicTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_intrinsic_tracker_safe_logging() {
        let src = [1u8; 24];
        let mut dst = [0u8; 24];
        let mut slot = 0u64;
        let mut tracker = IntrinsicTracker::new();

        tracker.track_memcpyopt(src.as_ptr(), dst.as_mut_ptr(), src.len());
        tracker.track_ipsccp(&mut slot as *mut u64, 0xCAFE);

        assert_eq!(tracker.ops.len(), 2);
        match tracker.ops[0] {
            MemoryOp::MemCpyOpt { promoted_words, len, .. } => {
                assert_eq!(len, 24);
                assert_eq!(promoted_words, 3);
            }
            _ => panic!("Expected MemCpyOpt"),
        }
    }
}
