struct Node {
    port1: atomic<u32>,
    port2: atomic<u32>,
}

struct State {
    active_nodes: atomic<u32>,
    interactions: atomic<u32>,
    free_list_head: atomic<i32>,
    _padding: u32,
}

@group(0) @binding(0) var<storage, read_write> arena: array<Node>;
@group(0) @binding(1) var<storage, read_write> free_list: array<u32>;
@group(0) @binding(2) var<storage, read_write> state: State;
@group(0) @binding(3) var<storage, read_write> slot_kind: array<atomic<u32>>;

const KIND_FREE: u32 = 0u;
const KIND_NODE: u32 = 1u;
const KIND_WIRE: u32 = 2u;
const KIND_VAR: u32 = 3u;

const TAG_VAR: u32 = 0u;
const TAG_REF: u32 = 1u;
const TAG_ERA: u32 = 2u;
const TAG_NUM: u32 = 3u;
const TAG_CON: u32 = 4u;
const TAG_DUP: u32 = 5u;
const TAG_OPR: u32 = 6u;
const TAG_SWI: u32 = 7u;

const EMPTY_PORT: u32 = 0xFFFFFFFFu;

fn get_tag(port: u32) -> u32 {
    return port & 0x7u;
}

fn get_val(port: u32) -> u32 {
    return port >> 3u;
}

fn make_port(tag: u32, val: u32) -> u32 {
    return (tag & 0x7u) | (val << 3u);
}

fn is_active_or_var(port: u32) -> bool {
    if (port == EMPTY_PORT) {
        return false;
    }
    let t = get_tag(port);
    return t >= TAG_CON || t == TAG_VAR;
}

fn push_free(idx: u32) {
    atomicStore(&slot_kind[idx], KIND_FREE);
    let prev = atomicAdd(&state.free_list_head, 1);
    if (prev >= 0 && u32(prev) < arrayLength(&free_list)) {
        free_list[u32(prev)] = idx;
        let active_cnt = atomicLoad(&state.active_nodes);
        if (active_cnt > 0u) {
            atomicSub(&state.active_nodes, 1u);
        }
    } else {
        atomicSub(&state.free_list_head, 1);
    }
}

fn pop_free() -> u32 {
    let prev = atomicSub(&state.free_list_head, 1);
    if (prev <= 0) {
        atomicAdd(&state.free_list_head, 1);
        return 0xFFFFFFFFu;
    }
    atomicAdd(&state.active_nodes, 1u);
    return free_list[u32(prev - 1)];
}

fn atomic_write_port(idx: u32, port_id: u32, val: u32) {
    if (port_id == 1u) {
        atomicStore(&arena[idx].port1, val);
    } else {
        atomicStore(&arena[idx].port2, val);
    }
}

fn try_link(wire_idx: u32, p1: u32, p2: u32) {
    if (p1 == EMPTY_PORT || p2 == EMPTY_PORT) {
        return;
    }

    let tag1 = get_tag(p1);
    let tag2 = get_tag(p2);
    let arena_len = arrayLength(&arena);

    // Wait-free linear TAG_VAR wire-slot deposit (portable atomicExchange only)
    if ((tag1 == TAG_VAR && tag2 != TAG_VAR) || (tag2 == TAG_VAR && tag1 != TAG_VAR)) {
        let var_port = select(p2, p1, tag1 == TAG_VAR);
        let other_port = select(p1, p2, tag1 == TAG_VAR);
        let v_slot = get_val(var_port);
        if (v_slot >= arena_len || v_slot == wire_idx) {
            return;
        }
        if (atomicLoad(&slot_kind[v_slot]) != KIND_VAR) {
            return;
        }
        let old_p1 = atomicExchange(&arena[wire_idx].port1, make_port(TAG_ERA, 0u));
        if (old_p1 != p1) {
            return;
        }
        atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));
        push_free(wire_idx);
        atomicAdd(&state.interactions, 1u);

        let prev = atomicExchange(&arena[v_slot].port1, other_port);
        if (prev != EMPTY_PORT) {
            atomicStore(&arena[v_slot].port2, prev);
            atomicStore(&slot_kind[v_slot], KIND_WIRE);
        }
        return;
    }

    if (tag1 >= TAG_CON && tag2 >= TAG_CON) {
        let idx1 = get_val(p1);
        let idx2 = get_val(p2);
        if (idx1 >= arena_len || idx2 >= arena_len) {
            return;
        }
        // Leave self-loops for cycle_gc
        if (idx1 == wire_idx && idx2 == wire_idx) {
            return;
        }

        // Atomically claim wire_idx (MSL/Vulkan/DX12 portable atomicExchange)
        let old_p1 = atomicExchange(&arena[wire_idx].port1, make_port(TAG_ERA, 0u));
        if (old_p1 != p1) {
            return;
        }
        atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));

        if (tag1 == tag2) {
            atomicAdd(&state.interactions, 1u);
            let a1 = atomicLoad(&arena[idx1].port1);
            let a2 = atomicLoad(&arena[idx1].port2);
            let b1 = atomicLoad(&arena[idx2].port1);
            let b2 = atomicLoad(&arena[idx2].port2);

            atomic_write_port(idx1, 1u, a1);
            atomic_write_port(idx1, 2u, b1);
            atomicStore(&slot_kind[idx1], KIND_WIRE);

            atomic_write_port(idx2, 1u, a2);
            atomic_write_port(idx2, 2u, b2);
            atomicStore(&slot_kind[idx2], KIND_WIRE);

            push_free(wire_idx);
        } else {
            // Commutation (2-SIC): allocate 4 commuted nodes + 4 internal TAG_VAR wire slots + 1 external wire slot
            let n1 = pop_free();
            let n2 = pop_free();
            let n3 = pop_free();
            let n4 = pop_free();
            let v11 = pop_free();
            let v12 = pop_free();
            let v21 = pop_free();
            let v22 = pop_free();
            let w4 = pop_free();

            if (n1 != 0xFFFFFFFFu && n2 != 0xFFFFFFFFu && n3 != 0xFFFFFFFFu && n4 != 0xFFFFFFFFu
                && v11 != 0xFFFFFFFFu && v12 != 0xFFFFFFFFu && v21 != 0xFFFFFFFFu && v22 != 0xFFFFFFFFu
                && w4 != 0xFFFFFFFFu) {
                atomicAdd(&state.interactions, 1u);

                let a1 = atomicLoad(&arena[idx1].port1);
                let a2 = atomicLoad(&arena[idx1].port2);
                let b1 = atomicLoad(&arena[idx2].port1);
                let b2 = atomicLoad(&arena[idx2].port2);

                // Initialize 4 internal linear wire slots (KIND_VAR)
                atomic_write_port(v11, 1u, EMPTY_PORT);
                atomic_write_port(v11, 2u, EMPTY_PORT);
                atomicStore(&slot_kind[v11], KIND_VAR);
                atomic_write_port(v12, 1u, EMPTY_PORT);
                atomic_write_port(v12, 2u, EMPTY_PORT);
                atomicStore(&slot_kind[v12], KIND_VAR);
                atomic_write_port(v21, 1u, EMPTY_PORT);
                atomic_write_port(v21, 2u, EMPTY_PORT);
                atomicStore(&slot_kind[v21], KIND_VAR);
                atomic_write_port(v22, 1u, EMPTY_PORT);
                atomic_write_port(v22, 2u, EMPTY_PORT);
                atomicStore(&slot_kind[v22], KIND_VAR);

                // Wire 4 commuted nodes (KIND_NODE) to internal linear slots (matching GNet::reduce)
                atomic_write_port(n1, 1u, make_port(TAG_VAR, v11));
                atomic_write_port(n1, 2u, make_port(TAG_VAR, v21));
                atomicStore(&slot_kind[n1], KIND_NODE);
                atomic_write_port(n2, 1u, make_port(TAG_VAR, v12));
                atomic_write_port(n2, 2u, make_port(TAG_VAR, v22));
                atomicStore(&slot_kind[n2], KIND_NODE);
                atomic_write_port(n3, 1u, make_port(TAG_VAR, v11));
                atomic_write_port(n3, 2u, make_port(TAG_VAR, v12));
                atomicStore(&slot_kind[n3], KIND_NODE);
                atomic_write_port(n4, 1u, make_port(TAG_VAR, v21));
                atomic_write_port(n4, 2u, make_port(TAG_VAR, v22));
                atomicStore(&slot_kind[n4], KIND_NODE);

                // Rewire all 4 external auxiliary ports (a1, a2, b1, b2) as KIND_WIRE
                atomic_write_port(idx1, 1u, make_port(tag2, n1));
                atomic_write_port(idx1, 2u, a1);
                atomicStore(&slot_kind[idx1], KIND_WIRE);

                atomic_write_port(idx2, 1u, make_port(tag2, n2));
                atomic_write_port(idx2, 2u, a2);
                atomicStore(&slot_kind[idx2], KIND_WIRE);

                atomic_write_port(wire_idx, 1u, make_port(tag1, n3));
                atomic_write_port(wire_idx, 2u, b1);
                atomicStore(&slot_kind[wire_idx], KIND_WIRE);

                atomic_write_port(w4, 1u, make_port(tag1, n4));
                atomic_write_port(w4, 2u, b2);
                atomicStore(&slot_kind[w4], KIND_WIRE);
            } else {
                // OOM rollback: restore claimed wire and return any popped slots cleanly
                if (n1 != 0xFFFFFFFFu) { push_free(n1); }
                if (n2 != 0xFFFFFFFFu) { push_free(n2); }
                if (n3 != 0xFFFFFFFFu) { push_free(n3); }
                if (n4 != 0xFFFFFFFFu) { push_free(n4); }
                if (v11 != 0xFFFFFFFFu) { push_free(v11); }
                if (v12 != 0xFFFFFFFFu) { push_free(v12); }
                if (v21 != 0xFFFFFFFFu) { push_free(v21); }
                if (v22 != 0xFFFFFFFFu) { push_free(v22); }
                if (w4 != 0xFFFFFFFFu) { push_free(w4); }
                atomic_write_port(wire_idx, 2u, p2);
                atomic_write_port(wire_idx, 1u, p1);
                atomicStore(&slot_kind[wire_idx], KIND_WIRE);
            }
        }
    } else if (tag1 >= TAG_CON && tag2 == TAG_NUM) {
        let idx1 = get_val(p1);
        let num_val = get_val(p2);
        if (idx1 >= arena_len) { return; }

        let old_p1 = atomicExchange(&arena[wire_idx].port1, make_port(TAG_ERA, 0u));
        if (old_p1 != p1) { return; }
        atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));

        if (tag1 == TAG_OPR) {
            atomicAdd(&state.interactions, 1u);
            let a1 = atomicLoad(&arena[idx1].port1);
            let a2 = atomicLoad(&arena[idx1].port2);
            var res_val: u32 = (num_val + 1u) & 0x1FFFFFFFu;
            if (get_tag(a1) == TAG_NUM && get_val(a1) > 0u) {
                res_val = (num_val + get_val(a1)) & 0x1FFFFFFFu;
            }
            push_free(wire_idx);
            if (is_active_or_var(a2)) {
                atomic_write_port(idx1, 1u, a2);
                atomic_write_port(idx1, 2u, make_port(TAG_NUM, res_val));
                atomicStore(&slot_kind[idx1], KIND_WIRE);
            } else {
                atomic_write_port(idx1, 1u, make_port(TAG_ERA, 0u));
                atomic_write_port(idx1, 2u, make_port(TAG_NUM, res_val));
                atomicStore(&slot_kind[idx1], KIND_NODE);
            }
        } else if (tag1 == TAG_SWI) {
            atomicAdd(&state.interactions, 1u);
            let z_branch = atomicLoad(&arena[idx1].port1);
            let nz_branch = atomicLoad(&arena[idx1].port2);
            if (num_val == 0u) {
                if (is_active_or_var(nz_branch)) {
                    atomic_write_port(wire_idx, 1u, nz_branch);
                    atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));
                    atomicStore(&slot_kind[wire_idx], KIND_WIRE);
                } else {
                    push_free(wire_idx);
                }
                atomic_write_port(idx1, 1u, make_port(TAG_ERA, 0u));
                atomic_write_port(idx1, 2u, z_branch);
                atomicStore(&slot_kind[idx1], KIND_NODE);
            } else {
                if (is_active_or_var(z_branch)) {
                    atomic_write_port(wire_idx, 1u, z_branch);
                    atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));
                    atomicStore(&slot_kind[wire_idx], KIND_WIRE);
                } else {
                    push_free(wire_idx);
                }
                if (is_active_or_var(nz_branch)) {
                    atomic_write_port(idx1, 1u, nz_branch);
                    atomic_write_port(idx1, 2u, make_port(TAG_NUM, num_val - 1u));
                    atomicStore(&slot_kind[idx1], KIND_WIRE);
                } else {
                    atomic_write_port(idx1, 1u, make_port(TAG_ERA, 0u));
                    atomic_write_port(idx1, 2u, nz_branch);
                    atomicStore(&slot_kind[idx1], KIND_NODE);
                }
            }
        }
    } else if (tag2 >= TAG_CON && tag1 == TAG_NUM) {
        let idx2 = get_val(p2);
        let num_val = get_val(p1);
        if (idx2 >= arena_len) { return; }

        let old_p1 = atomicExchange(&arena[wire_idx].port1, make_port(TAG_ERA, 0u));
        if (old_p1 != p1) { return; }
        atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));

        if (tag2 == TAG_OPR) {
            atomicAdd(&state.interactions, 1u);
            let a1 = atomicLoad(&arena[idx2].port1);
            let a2 = atomicLoad(&arena[idx2].port2);
            var res_val: u32 = (num_val + 1u) & 0x1FFFFFFFu;
            if (get_tag(a1) == TAG_NUM && get_val(a1) > 0u) {
                res_val = (num_val + get_val(a1)) & 0x1FFFFFFFu;
            }
            push_free(wire_idx);
            if (is_active_or_var(a2)) {
                atomic_write_port(idx2, 1u, a2);
                atomic_write_port(idx2, 2u, make_port(TAG_NUM, res_val));
                atomicStore(&slot_kind[idx2], KIND_WIRE);
            } else {
                atomic_write_port(idx2, 1u, make_port(TAG_ERA, 0u));
                atomic_write_port(idx2, 2u, make_port(TAG_NUM, res_val));
                atomicStore(&slot_kind[idx2], KIND_NODE);
            }
        } else if (tag2 == TAG_SWI) {
            atomicAdd(&state.interactions, 1u);
            let z_branch = atomicLoad(&arena[idx2].port1);
            let nz_branch = atomicLoad(&arena[idx2].port2);
            if (num_val == 0u) {
                if (is_active_or_var(nz_branch)) {
                    atomic_write_port(wire_idx, 1u, nz_branch);
                    atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));
                    atomicStore(&slot_kind[wire_idx], KIND_WIRE);
                } else {
                    push_free(wire_idx);
                }
                atomic_write_port(idx2, 1u, make_port(TAG_ERA, 0u));
                atomic_write_port(idx2, 2u, z_branch);
                atomicStore(&slot_kind[idx2], KIND_NODE);
            } else {
                if (is_active_or_var(z_branch)) {
                    atomic_write_port(wire_idx, 1u, z_branch);
                    atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));
                    atomicStore(&slot_kind[wire_idx], KIND_WIRE);
                } else {
                    push_free(wire_idx);
                }
                if (is_active_or_var(nz_branch)) {
                    atomic_write_port(idx2, 1u, nz_branch);
                    atomic_write_port(idx2, 2u, make_port(TAG_NUM, num_val - 1u));
                    atomicStore(&slot_kind[idx2], KIND_WIRE);
                } else {
                    atomic_write_port(idx2, 1u, make_port(TAG_ERA, 0u));
                    atomic_write_port(idx2, 2u, nz_branch);
                    atomicStore(&slot_kind[idx2], KIND_NODE);
                }
            }
        }
    } else if ((tag1 >= TAG_CON && tag2 == TAG_ERA) || (tag2 >= TAG_CON && tag1 == TAG_ERA)) {
        let target_idx = select(get_val(p2), get_val(p1), tag1 >= TAG_CON);
        if (target_idx >= arena_len) { return; }

        let old_p1 = atomicExchange(&arena[wire_idx].port1, make_port(TAG_ERA, 0u));
        if (old_p1 != p1) { return; }
        atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));

        atomicAdd(&state.interactions, 1u);
        let a1 = atomicLoad(&arena[target_idx].port1);
        let a2 = atomicLoad(&arena[target_idx].port2);

        if (is_active_or_var(a1)) {
            atomic_write_port(wire_idx, 1u, a1);
            atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));
            atomicStore(&slot_kind[wire_idx], KIND_WIRE);
        } else {
            push_free(wire_idx);
        }

        if (is_active_or_var(a2)) {
            atomic_write_port(target_idx, 1u, a2);
            atomic_write_port(target_idx, 2u, make_port(TAG_ERA, 0u));
            atomicStore(&slot_kind[target_idx], KIND_WIRE);
        } else {
            atomic_write_port(target_idx, 1u, make_port(TAG_ERA, 0u));
            atomic_write_port(target_idx, 2u, make_port(TAG_ERA, 0u));
            push_free(target_idx);
        }
    }
}

const MAX_GC_ISLAND: u32 = 32u;

@compute @workgroup_size(64)
fn cycle_gc(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let idx = global_id.x;
    let arena_len = arrayLength(&arena);
    if (idx >= arena_len) {
        return;
    }
    if (atomicLoad(&slot_kind[idx]) == KIND_FREE) {
        return;
    }

    let init_p1 = atomicLoad(&arena[idx].port1);
    let init_p2 = atomicLoad(&arena[idx].port2);
    if (init_p1 == EMPTY_PORT || init_p2 == EMPTY_PORT) {
        return;
    }
    if (get_tag(init_p1) < TAG_CON || get_tag(init_p2) < TAG_CON) {
        return;
    }

    // Bounded forward closure from `idx`: every member must point strictly to other
    // arena nodes (tag >= TAG_CON) inside the closed island.
    var visited: array<u32, 32>;
    visited[0] = idx;
    var count: u32 = 1u;
    var head: u32 = 0u;
    var min_id: u32 = idx;

    while (head < count) {
        let cur = visited[head];
        head = head + 1u;
        if (atomicLoad(&slot_kind[cur]) == KIND_FREE) {
            return;
        }
        let cp1 = atomicLoad(&arena[cur].port1);
        let cp2 = atomicLoad(&arena[cur].port2);
        if (cp1 == EMPTY_PORT || cp2 == EMPTY_PORT) {
            return;
        }
        if (get_tag(cp1) < TAG_CON || get_tag(cp2) < TAG_CON) {
            return;
        }
        let targets = array<u32, 2>(get_val(cp1), get_val(cp2));
        for (var ti = 0u; ti < 2u; ti = ti + 1u) {
            let nxt = targets[ti];
            if (nxt >= arena_len) {
                return;
            }
            var seen = false;
            for (var vi = 0u; vi < count; vi = vi + 1u) {
                if (visited[vi] == nxt) {
                    seen = true;
                    break;
                }
            }
            if (!seen) {
                if (count >= MAX_GC_ISLAND) {
                    return;
                }
                visited[count] = nxt;
                count = count + 1u;
                if (nxt < min_id) {
                    min_id = nxt;
                }
            }
        }
    }

    // Only the canonical minimum-index thread reclaims the island (zero double-free race)
    if (idx != min_id) {
        return;
    }

    // Verify no live external slot references any node in this closed island
    for (var other = 0u; other < arena_len; other = other + 1u) {
        if (atomicLoad(&slot_kind[other]) == KIND_FREE) {
            continue;
        }
        var in_island = false;
        for (var vi = 0u; vi < count; vi = vi + 1u) {
            if (visited[vi] == other) {
                in_island = true;
                break;
            }
        }
        if (in_island) {
            continue;
        }
        let op1 = atomicLoad(&arena[other].port1);
        let op2 = atomicLoad(&arena[other].port2);
        if (op1 != EMPTY_PORT && get_tag(op1) >= TAG_CON) {
            let v1 = get_val(op1);
            for (var vi = 0u; vi < count; vi = vi + 1u) {
                if (visited[vi] == v1) {
                    return;
                }
            }
        }
        if (op2 != EMPTY_PORT && get_tag(op2) >= TAG_CON) {
            let v2 = get_val(op2);
            for (var vi = 0u; vi < count; vi = vi + 1u) {
                if (visited[vi] == v2) {
                    return;
                }
            }
        }
    }

    // Reclaim every node in the verified disconnected cycle island
    for (var vi = 0u; vi < count; vi = vi + 1u) {
        let member = visited[vi];
        atomic_write_port(member, 1u, make_port(TAG_ERA, 0u));
        atomic_write_port(member, 2u, make_port(TAG_ERA, 0u));
        push_free(member);
    }
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let idx = global_id.x;
    if (idx >= arrayLength(&arena)) {
        return;
    }
    if (atomicLoad(&slot_kind[idx]) != KIND_WIRE) {
        return;
    }

    let p1 = atomicLoad(&arena[idx].port1);
    let p2 = atomicLoad(&arena[idx].port2);
    if (p1 == EMPTY_PORT || p2 == EMPTY_PORT) {
        return;
    }
    try_link(idx, p1, p2);
}
