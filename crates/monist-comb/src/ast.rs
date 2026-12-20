use crate::ir::Comb;
use bytemuck::{Pod, Zeroable};
use std::collections::{HashMap, HashSet};

/// Packed 32-bit interaction-net port: 3-bit tag (`bits 0..=2`) + 29-bit value/address (`bits 3..=31`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Pod, Zeroable)]
#[repr(transparent)]
pub struct Port(pub u32);

impl Port {
    pub fn new(tag: u32, val: u32) -> Self {
        debug_assert!(val < (1u32 << 29), "Port address/value exceeds 29-bit range");
        Port((tag & 0x7) | (val << 3))
    }

    pub fn tag(self) -> u32 {
        self.0 & 0x7
    }

    pub fn val(self) -> u32 {
        self.0 >> 3
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct Node {
    pub port1: u32,
    pub port2: u32,
}

impl Node {
    pub fn new(p1: Port, p2: Port) -> Self {
        Node {
            port1: p1.0,
            port2: p2.0,
        }
    }

    pub fn port1(self) -> Port {
        Port(self.port1)
    }

    pub fn port2(self) -> Port {
        Port(self.port2)
    }
}

pub const TAG_VAR: u32 = 0;
pub const TAG_REF: u32 = 1;
pub const TAG_ERA: u32 = 2;
pub const TAG_NUM: u32 = 3;
pub const TAG_CON: u32 = 4;
pub const TAG_DUP: u32 = 5;
pub const TAG_OPR: u32 = 6;
pub const TAG_SWI: u32 = 7;

// Well-known TAG_REF payload IDs for lowered combinators & logical connectives
pub const REF_I: u32 = 1;
pub const REF_K: u32 = 2;
pub const REF_S: u32 = 3;
pub const REF_B: u32 = 4;
pub const REF_C: u32 = 5;
pub const REF_T: u32 = 6;
pub const REF_EQ: u32 = 7;
pub const REF_MEM: u32 = 8;
pub const REF_NEG: u32 = 9;
pub const REF_CONJ: u32 = 10;
pub const REF_DISJ: u32 = 11;
pub const REF_IMPL: u32 = 12;
pub const REF_FORALL: u32 = 13;
pub const REF_TERMINAL: u32 = 14;

#[derive(Debug, Clone, Default)]
pub struct GNet {
    pub nodes: Vec<Node>,
    pub vars: Vec<Port>,
    pub redexes: Vec<(Port, Port)>,
    pub free_list: Vec<u32>,
}

impl GNet {
    pub fn new(capacity: usize) -> Self {
        let mut free_list = Vec::with_capacity(capacity);
        for i in (0..capacity).rev() {
            free_list.push(i as u32);
        }
        let nodes = vec![Node::new(Port(0), Port(0)); capacity];

        Self {
            nodes,
            vars: Vec::new(),
            redexes: Vec::new(),
            free_list,
        }
    }

    pub fn alloc_node(&mut self, p1: Port, p2: Port) -> u32 {
        if let Some(idx) = self.free_list.pop() {
            self.nodes[idx as usize] = Node::new(p1, p2);
            idx
        } else {
            panic!("GNet OOM: free_list exhausted");
        }
    }

    pub fn alloc_var(&mut self) -> u32 {
        let idx = self.vars.len() as u32;
        self.vars.push(Port::new(TAG_ERA, 0));
        idx
    }

    pub fn link(&mut self, p1: Port, p2: Port) {
        if p1.tag() == TAG_ERA && p2.tag() == TAG_ERA {
            return;
        }

        if p1.tag() == TAG_ERA {
            self.erase(p2);
            return;
        }

        if p2.tag() == TAG_ERA {
            self.erase(p1);
            return;
        }

        if p1.tag() >= TAG_CON && p2.tag() >= TAG_CON {
            self.redexes.push((p1, p2));
            return;
        }

        if p1.tag() == TAG_VAR && (p1.val() as usize) < self.vars.len() {
            self.vars[p1.val() as usize] = p2;
        }
        if p2.tag() == TAG_VAR && (p2.val() as usize) < self.vars.len() {
            self.vars[p2.val() as usize] = p1;
        }
    }

    /// Iterative, cycle-safe erasure that cannot stack-overflow on cyclic nets.
    fn erase(&mut self, root: Port) {
        let mut stack = vec![root];
        let mut visited_nodes: HashSet<usize> = HashSet::new();

        while let Some(port) = stack.pop() {
            if port.tag() >= TAG_CON {
                let idx = port.val() as usize;
                if idx < self.nodes.len() && visited_nodes.insert(idx) {
                    let node = self.nodes[idx];
                    self.nodes[idx] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                    self.free_list.push(idx as u32);
                    if node.port1().tag() != TAG_ERA {
                        stack.push(node.port1());
                    }
                    if node.port2().tag() != TAG_ERA {
                        stack.push(node.port2());
                    }
                }
            } else if port.tag() == TAG_VAR {
                let vidx = port.val() as usize;
                if vidx < self.vars.len() {
                    self.vars[vidx] = Port::new(TAG_ERA, 0);
                }
            }
        }
    }

    pub fn reduce(&mut self, k_iteration_limit: usize, sc_depth: usize) -> Result<usize, &'static str> {
        let mut iterations = 0;

        // Buss's polynomial-time bounded arithmetic (Σ_1^b)
        let dynamic_limit = if sc_depth > 0 {
            k_iteration_limit >> (sc_depth.min(31))
        } else {
            k_iteration_limit
        };

        while let Some((p1, p2)) = self.redexes.pop() {
            if iterations >= dynamic_limit {
                if sc_depth > 0 {
                    return Err("SC_CUT_HALT: Strongly Cantorian Execution Limit Exceeded (Σ_1^b boundary hit).");
                } else {
                    return Err("K_ITERATION_HALT: Topological Execution Limit Exceeded.");
                }
            }
            iterations += 1;

            // 2-SIC Topological Rewrite Rules
            if p1.tag() == p2.tag() {
                // Annihilation: identical active nodes (CON-CON, DUP-DUP) link straight across.
                let n1 = self.nodes[p1.val() as usize];
                let n2 = self.nodes[p2.val() as usize];
                self.nodes[p1.val() as usize] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                self.nodes[p2.val() as usize] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                self.free_list.push(p1.val());
                self.free_list.push(p2.val());
                self.link(n1.port1(), n2.port1());
                self.link(n1.port2(), n2.port2());
            } else if (p1.tag() == TAG_DUP && p2.tag() == TAG_CON)
                || (p1.tag() == TAG_CON && p2.tag() == TAG_DUP)
            {
                // Commutation: Duplicator commutes through Constructor using 4 freshly allocated
                // nodes and 4 dedicated wire variables (v0..v3) so indices never collide.
                let (p_dup, p_con) = if p1.tag() == TAG_DUP { (p1, p2) } else { (p2, p1) };
                let n_dup = self.nodes[p_dup.val() as usize];
                let n_con = self.nodes[p_con.val() as usize];
                let d1 = n_dup.port1();
                let d2 = n_dup.port2();
                let c1 = n_con.port1();
                let c2 = n_con.port2();

                self.nodes[p_dup.val() as usize] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                self.nodes[p_con.val() as usize] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                self.free_list.push(p_dup.val());
                self.free_list.push(p_con.val());

                if self.free_list.len() >= 4 {
                    let v11 = Port::new(TAG_VAR, self.alloc_var());
                    let v12 = Port::new(TAG_VAR, self.alloc_var());
                    let v21 = Port::new(TAG_VAR, self.alloc_var());
                    let v22 = Port::new(TAG_VAR, self.alloc_var());

                    let c1_idx = self.alloc_node(v11, v21);
                    let c2_idx = self.alloc_node(v12, v22);
                    let d1_idx = self.alloc_node(v11, v12);
                    let d2_idx = self.alloc_node(v21, v22);

                    self.link(Port::new(TAG_CON, c1_idx), d1);
                    self.link(Port::new(TAG_CON, c2_idx), d2);
                    self.link(Port::new(TAG_DUP, d1_idx), c1);
                    self.link(Port::new(TAG_DUP, d2_idx), c2);
                } else {
                    return Err("GNET_OOM: Commutation requires 4 free nodes.");
                }
            } else {
                // Erase mismatched active pair cleanly
                self.free_list.push(p1.val());
                self.free_list.push(p2.val());
            }
        }

        Ok(iterations)
    }

    /// Lowers a `Comb` AST into an interaction-net `GNet`, preserving distinct combinator
    /// references (`I`, `K`, `S`, `B`, `C`, `T`, logical ops), shared named variables
    /// (via `DUP` fan-out when referenced more than once), and `CON` application nodes.
    pub fn from_comb(comb: &Comb, capacity: usize) -> Self {
        let mut net = GNet::new(capacity);
        let root_var_idx = net.alloc_var();
        let mut var_env: HashMap<String, u32> = HashMap::new();
        let root = Self::build_comb(&mut net, comb, &mut var_env);
        net.link(Port::new(TAG_VAR, root_var_idx), root);
        net
    }

    fn build_comb(net: &mut GNet, comb: &Comb, var_env: &mut HashMap<String, u32>) -> Port {
        match comb {
            Comb::I => Port::new(TAG_REF, REF_I),
            Comb::K => Port::new(TAG_REF, REF_K),
            Comb::S => Port::new(TAG_REF, REF_S),
            Comb::B => Port::new(TAG_REF, REF_B),
            Comb::C => Port::new(TAG_REF, REF_C),
            Comb::T => Port::new(TAG_REF, REF_T),
            Comb::Eq => Port::new(TAG_REF, REF_EQ),
            Comb::Mem => Port::new(TAG_REF, REF_MEM),
            Comb::Neg => Port::new(TAG_REF, REF_NEG),
            Comb::Conj => Port::new(TAG_REF, REF_CONJ),
            Comb::Disj => Port::new(TAG_REF, REF_DISJ),
            Comb::Impl => Port::new(TAG_REF, REF_IMPL),
            Comb::Forall => Port::new(TAG_REF, REF_FORALL),
            Comb::Terminal(_) => Port::new(TAG_REF, REF_TERMINAL),
            Comb::Var(name) => {
                if let Some(&existing_var) = var_env.get(name) {
                    // Shared variable reference: insert a DUP node linking original + new wire
                    let fresh_a = Port::new(TAG_VAR, net.alloc_var());
                    let fresh_b = Port::new(TAG_VAR, net.alloc_var());
                    let dup_idx = net.alloc_node(fresh_a, fresh_b);
                    net.link(Port::new(TAG_VAR, existing_var), Port::new(TAG_DUP, dup_idx));
                    fresh_b
                } else {
                    let v_idx = net.alloc_var();
                    var_env.insert(name.clone(), v_idx);
                    Port::new(TAG_VAR, v_idx)
                }
            }
            Comb::Limit(_, _, inner) | Comb::Susp(_, inner) => Self::build_comb(net, inner, var_env),
            Comb::App(left, right) => {
                let l_port = Self::build_comb(net, left, var_env);
                let r_port = Self::build_comb(net, right, var_env);
                let node_idx = net.alloc_node(l_port, r_port);
                Port::new(TAG_CON, node_idx)
            }
        }
    }

    pub fn to_comb_string(&self) -> String {
        if self.vars.is_empty() {
            return "Empty Net".to_string();
        }
        let root_port = self.vars[0];
        let mut string = self.port_to_string(root_port, 0);
        if string.len() > 120 {
            string.truncate(117);
            string.push_str("...");
        }
        string
    }

    fn port_to_string(&self, port: Port, depth: usize) -> String {
        if depth > 12 {
            return "...".to_string();
        }
        match port.tag() {
            TAG_VAR => format!("Var({})", port.val()),
            TAG_REF => match port.val() {
                REF_I => "I".to_string(),
                REF_K => "K".to_string(),
                REF_S => "S".to_string(),
                REF_B => "B".to_string(),
                REF_C => "C".to_string(),
                REF_T => "T".to_string(),
                REF_EQ => "Eq".to_string(),
                REF_MEM => "Mem".to_string(),
                REF_NEG => "Neg".to_string(),
                REF_CONJ => "Conj".to_string(),
                REF_DISJ => "Disj".to_string(),
                REF_IMPL => "Impl".to_string(),
                REF_FORALL => "Forall".to_string(),
                REF_TERMINAL => "Terminal".to_string(),
                other => format!("Ref({})", other),
            },
            TAG_ERA => "Era".to_string(),
            TAG_NUM => format!("Num({})", port.val()),
            TAG_CON => {
                let idx = port.val() as usize;
                if idx < self.nodes.len() {
                    let node = &self.nodes[idx];
                    format!(
                        "App({}, {})",
                        self.port_to_string(node.port1(), depth + 1),
                        self.port_to_string(node.port2(), depth + 1)
                    )
                } else {
                    "Invalid(CON)".to_string()
                }
            }
            TAG_DUP => {
                let idx = port.val() as usize;
                if idx < self.nodes.len() {
                    let node = &self.nodes[idx];
                    format!(
                        "Dup({}, {})",
                        self.port_to_string(node.port1(), depth + 1),
                        self.port_to_string(node.port2(), depth + 1)
                    )
                } else {
                    "Invalid(DUP)".to_string()
                }
            }
            _ => format!("Tag({}:{})", port.tag(), port.val()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gnet_from_comb_preserves_combinators() {
        let term = Comb::S.app(Comb::K).app(Comb::I);
        let net = GNet::from_comb(&term, 32);
        assert_eq!(net.to_comb_string(), "App(App(S, K), I)");
    }

    #[test]
    fn test_gnet_annihilation_and_commutation() {
        // Annihilation: CON(v1, v2) <-> CON(NUM 7, NUM 9)
        let mut net = GNet::new(32);
        let v1 = net.alloc_var();
        let v2 = net.alloc_var();
        let c1 = net.alloc_node(Port::new(TAG_VAR, v1), Port::new(TAG_VAR, v2));
        let c2 = net.alloc_node(Port::new(TAG_NUM, 7), Port::new(TAG_NUM, 9));
        net.link(Port::new(TAG_CON, c1), Port::new(TAG_CON, c2));
        let iters = net.reduce(10, 0).expect("annihilation must succeed");
        assert_eq!(iters, 1);
        assert_eq!(net.vars[v1 as usize], Port::new(TAG_NUM, 7));
        assert_eq!(net.vars[v2 as usize], Port::new(TAG_NUM, 9));

        // Commutation: DUP <-> CON requires >= 4 free nodes and allocates fresh wire vars cleanly
        let mut net2 = GNet::new(16);
        let d_a = net2.alloc_var();
        let d_b = net2.alloc_var();
        let c_a = net2.alloc_var();
        let c_b = net2.alloc_var();
        let dup = net2.alloc_node(Port::new(TAG_VAR, d_a), Port::new(TAG_VAR, d_b));
        let con = net2.alloc_node(Port::new(TAG_VAR, c_a), Port::new(TAG_VAR, c_b));
        net2.link(Port::new(TAG_DUP, dup), Port::new(TAG_CON, con));
        let iters2 = net2.reduce(10, 0).expect("commutation must succeed");
        assert_eq!(iters2, 1);
        assert_eq!(net2.vars[d_a as usize].tag(), TAG_CON);
        assert_eq!(net2.vars[d_b as usize].tag(), TAG_CON);
        assert_eq!(net2.vars[c_a as usize].tag(), TAG_DUP);
        assert_eq!(net2.vars[c_b as usize].tag(), TAG_DUP);
    }

    #[test]
    fn test_gnet_cyclic_erase_does_not_stack_overflow() {
        let mut net = GNet::new(8);
        let idx = net.alloc_node(Port(0), Port(0));
        net.nodes[idx as usize] = Node::new(Port::new(TAG_CON, idx), Port::new(TAG_CON, idx));
        net.link(Port::new(TAG_ERA, 0), Port::new(TAG_CON, idx));
        assert_eq!(net.nodes[idx as usize].port1().tag(), TAG_ERA);
        assert_eq!(net.nodes[idx as usize].port2().tag(), TAG_ERA);
    }
}
