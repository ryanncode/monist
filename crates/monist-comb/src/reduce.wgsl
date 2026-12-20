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

const TAG_VAR: u32 = 0u;
const TAG_REF: u32 = 1u;
const TAG_ERA: u32 = 2u;
const TAG_NUM: u32 = 3u;
const TAG_CON: u32 = 4u;
const TAG_DUP: u32 = 5u;
const TAG_OPR: u32 = 6u;
const TAG_SWI: u32 = 7u;

fn get_tag(port: u32) -> u32 {
    return port & 0x7u;
}

fn get_val(port: u32) -> u32 {
    return port >> 3u;
}

fn make_port(tag: u32, val: u32) -> u32 {
    return (tag & 0x7u) | (val << 3u);
}

fn push_free(idx: u32) {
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
    let tag1 = get_tag(p1);
    let tag2 = get_tag(p2);
    let arena_len = arrayLength(&arena);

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
        atomicAdd(&state.interactions, 1u);

        if (tag1 == tag2) {
            let a1 = atomicLoad(&arena[idx1].port1);
            let a2 = atomicLoad(&arena[idx1].port2);
            let b1 = atomicLoad(&arena[idx2].port1);
            let b2 = atomicLoad(&arena[idx2].port2);

            atomic_write_port(idx1, 1u, a1);
            atomic_write_port(idx1, 2u, b1);
            atomic_write_port(idx2, 1u, a2);
            atomic_write_port(idx2, 2u, b2);
            push_free(wire_idx);
        } else {
            let n1 = pop_free();
            let n2 = pop_free();
            let n3 = pop_free();
            let n4 = pop_free();

            if (n1 != 0xFFFFFFFFu && n2 != 0xFFFFFFFFu && n3 != 0xFFFFFFFFu && n4 != 0xFFFFFFFFu) {
                atomic_write_port(n1, 1u, make_port(tag2, n3));
                atomic_write_port(n1, 2u, make_port(tag2, n4));
                atomic_write_port(n2, 1u, make_port(tag2, n3));
                atomic_write_port(n2, 2u, make_port(tag2, n4));
                atomic_write_port(n3, 1u, make_port(tag1, n1));
                atomic_write_port(n3, 2u, make_port(tag1, n2));
                atomic_write_port(n4, 1u, make_port(tag1, n1));
                atomic_write_port(n4, 2u, make_port(tag1, n2));

                atomic_write_port(idx1, 1u, make_port(TAG_ERA, 0u));
                atomic_write_port(idx1, 2u, make_port(TAG_ERA, 0u));
                atomic_write_port(idx2, 1u, make_port(TAG_ERA, 0u));
                atomic_write_port(idx2, 2u, make_port(TAG_ERA, 0u));
                push_free(idx1);
                push_free(idx2);
                push_free(wire_idx);
            } else {
                if (n1 != 0xFFFFFFFFu) { push_free(n1); }
                if (n2 != 0xFFFFFFFFu) { push_free(n2); }
                if (n3 != 0xFFFFFFFFu) { push_free(n3); }
                if (n4 != 0xFFFFFFFFu) { push_free(n4); }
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
            atomic_write_port(idx1, 1u, make_port(TAG_ERA, 0u));
            atomic_write_port(idx1, 2u, make_port(TAG_NUM, num_val + 1u));
            push_free(wire_idx);
        } else if (tag1 == TAG_SWI) {
            atomicAdd(&state.interactions, 1u);
            atomic_write_port(idx1, 1u, make_port(TAG_ERA, 0u));
            atomic_write_port(idx1, 2u, make_port(TAG_ERA, 0u));
            push_free(wire_idx);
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
            atomic_write_port(idx2, 1u, make_port(TAG_ERA, 0u));
            atomic_write_port(idx2, 2u, make_port(TAG_NUM, num_val + 1u));
            push_free(wire_idx);
        } else if (tag2 == TAG_SWI) {
            atomicAdd(&state.interactions, 1u);
            atomic_write_port(idx2, 1u, make_port(TAG_ERA, 0u));
            atomic_write_port(idx2, 2u, make_port(TAG_ERA, 0u));
            push_free(wire_idx);
        }
    } else if ((tag1 >= TAG_CON && tag2 == TAG_ERA) || (tag2 >= TAG_CON && tag1 == TAG_ERA)) {
        let target_idx = select(get_val(p2), get_val(p1), tag1 >= TAG_CON);
        if (target_idx >= arena_len) { return; }

        let old_p1 = atomicExchange(&arena[wire_idx].port1, make_port(TAG_ERA, 0u));
        if (old_p1 != p1) { return; }
        atomic_write_port(wire_idx, 2u, make_port(TAG_ERA, 0u));

        atomicAdd(&state.interactions, 1u);
        atomic_write_port(target_idx, 1u, make_port(TAG_ERA, 0u));
        atomic_write_port(target_idx, 2u, make_port(TAG_ERA, 0u));
        push_free(target_idx);
        push_free(wire_idx);
    }
}

@compute @workgroup_size(64)
fn cycle_gc(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let idx = global_id.x;
    if (idx >= arrayLength(&arena)) {
        return;
    }

    let p1 = atomicLoad(&arena[idx].port1);
    let p2 = atomicLoad(&arena[idx].port2);
    let tag1 = get_tag(p1);
    let tag2 = get_tag(p2);

    // Detect isolated self-referencing cycle (both ports point back to idx)
    if (tag1 >= TAG_CON && tag2 >= TAG_CON) {
        let val1 = get_val(p1);
        let val2 = get_val(p2);
        if (val1 == idx && val2 == idx) {
            atomic_write_port(idx, 1u, make_port(TAG_ERA, 0u));
            atomic_write_port(idx, 2u, make_port(TAG_ERA, 0u));
            push_free(idx);
        }
    }
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let idx = global_id.x;
    if (idx >= arrayLength(&arena)) {
        return;
    }

    let p1 = atomicLoad(&arena[idx].port1);
    let p2 = atomicLoad(&arena[idx].port2);
    try_link(idx, p1, p2);
}
