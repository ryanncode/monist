use crate::ast::{GNet, Node, Port, TAG_CON, TAG_ERA, TAG_NUM, TAG_OPR, TAG_SWI, TAG_VAR};
use bytemuck::{Pod, Zeroable};
use std::borrow::Cow;
use wgpu::util::DeviceExt;

const EMPTY_PORT: u32 = 0xFFFF_FFFF;
const KIND_FREE: u32 = 0;
const KIND_NODE: u32 = 1;
const KIND_WIRE: u32 = 2;
const KIND_VAR: u32 = 3;

fn is_active_or_var(port: Port) -> bool {
    port.0 != EMPTY_PORT && (port.tag() >= TAG_CON || port.tag() == TAG_VAR)
}

/// Classifies each arena slot into `KIND_FREE`, `KIND_NODE` (auxiliary ports of a node
/// targeted by another slot's active port), or `KIND_WIRE` (top-level active-pair wire).
/// Prevents node auxiliary ports from falsely interacting with their own siblings.
fn classify_slots(net: &GNet) -> Vec<u32> {
    let n = net.nodes.len();
    let mut kinds = vec![KIND_WIRE; n];
    for &free_idx in &net.free_list {
        if (free_idx as usize) < n {
            kinds[free_idx as usize] = KIND_FREE;
        }
    }
    for (idx, node) in net.nodes.iter().enumerate() {
        if kinds[idx] == KIND_FREE {
            continue;
        }
        let p1 = node.port1();
        let p2 = node.port2();
        if p1.tag() >= TAG_CON {
            let target = p1.val() as usize;
            if target < n && target != idx && kinds[target] != KIND_FREE {
                kinds[target] = KIND_NODE;
            }
        }
        if p2.tag() >= TAG_CON {
            let target = p2.val() as usize;
            if target < n && target != idx && kinds[target] != KIND_FREE {
                kinds[target] = KIND_NODE;
            }
        }
    }
    kinds
}

/// Counts remaining active wire pairs in a `GNet` arena using the exact slot
/// classification and redex criteria mirrored between `reduce.wgsl` and CPU fallback.
pub fn count_active_wire_pairs(net: &GNet) -> usize {
    let slot_kinds = classify_slots(net);
    let arena_len = net.nodes.len();
    let mut active = 0usize;
    for (idx, &kind) in slot_kinds.iter().enumerate() {
        if kind != KIND_WIRE {
            continue;
        }
        let p1 = net.nodes[idx].port1();
        let p2 = net.nodes[idx].port2();
        if p1.0 == EMPTY_PORT || p2.0 == EMPTY_PORT {
            continue;
        }
        let t1 = p1.tag();
        let t2 = p2.tag();
        let is_active = (t1 >= TAG_CON && t2 >= TAG_CON)
            || (t1 == TAG_OPR && t2 == TAG_NUM)
            || (t2 == TAG_OPR && t1 == TAG_NUM)
            || (t1 == TAG_SWI && t2 == TAG_NUM)
            || (t2 == TAG_SWI && t1 == TAG_NUM)
            || (t1 >= TAG_CON && t2 == TAG_ERA)
            || (t2 >= TAG_CON && t1 == TAG_ERA);
        if is_active {
            // Verify node indices are in bounds before counting as reducible
            let valid_1 = t1 < TAG_CON || (p1.val() as usize) < arena_len;
            let valid_2 = t2 < TAG_CON || (p2.val() as usize) < arena_len;
            if valid_1 && valid_2 {
                active += 1;
            }
        }
    }
    active
}

/// Tracks the execution state of the WGPU compute pipeline.
/// Aligned to 16 bytes for WebGPU `struct` compatibility.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct GpuState {
    pub active_nodes: u32,
    pub interactions: u32,
    pub free_list_head: u32,
    pub _padding: u32,
}

struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    gc_pipeline: wgpu::ComputePipeline,
}

/// Shared WGPU adapter/device acquisition helper for standalone GPU demos and tools.
/// Returns `None` cleanly in headless or sandboxed environments so callers can fall back
/// to CPU execution without panicking.
pub async fn request_wgpu_device() -> Option<(wgpu::AdapterInfo, wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::default();
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
        })
        .await?;
    let info = adapter.get_info();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor::default(), None)
        .await
        .ok()?;
    Some((info, device, queue))
}

/// Interaction Net reduction executor backed by WGPU compute shaders (`reduce.wgsl`),
/// with a deterministic CPU fallback implementing the exact same rewrite + `cycle_gc`
/// semantics when no GPU adapter is present (e.g., headless CI or sandboxed environments).
pub struct WgpuExecutor {
    gpu: Option<GpuContext>,
}

impl Default for WgpuExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl WgpuExecutor {
    /// Attempts to initialize a hardware/WGPU GPU context; returns `None` if unavailable.
    pub fn try_new() -> Option<Self> {
        let gpu = Self::init_gpu()?;
        Some(Self { gpu: Some(gpu) })
    }

    /// Creates an executor using WGPU when an adapter is available, or gracefully
    /// falling back to the deterministic CPU mirror when running headless.
    pub fn new() -> Self {
        Self {
            gpu: Self::init_gpu(),
        }
    }

    pub fn is_gpu_accelerated(&self) -> bool {
        self.gpu.is_some()
    }

    fn init_gpu() -> Option<GpuContext> {
        pollster::block_on(async {
            let instance = wgpu::Instance::default();
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    force_fallback_adapter: false,
                    compatible_surface: None,
                })
                .await?;

            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor::default(), None)
                .await
                .ok()?;

            let shader_src = include_str!("reduce.wgsl");
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Reduce Shader"),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(shader_src)),
            });

            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Reduce Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "main",
            });

            let gc_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("GC Pipeline"),
                layout: None,
                module: &shader,
                entry_point: "cycle_gc",
            });

            Some(GpuContext {
                device,
                queue,
                pipeline,
                gc_pipeline,
            })
        })
    }

    /// Executes a Graph Reduction + Cycle GC pass on the provided `GNet`.
    pub fn execute(&self, net: &GNet) -> (GNet, GpuState) {
        if let Some(gpu) = &self.gpu {
            self.execute_gpu(gpu, net)
        } else {
            Self::execute_cpu_fallback(net)
        }
    }

    fn execute_gpu(&self, gpu: &GpuContext, net: &GNet) -> (GNet, GpuState) {
        pollster::block_on(async {
            let mut free_list_storage = net.free_list.clone();
            if free_list_storage.len() < net.nodes.len() {
                free_list_storage.resize(net.nodes.len(), 0);
            }
            let free_head = net.free_list.len() as u32;
            let active_nodes = net.nodes.len().saturating_sub(net.free_list.len()).max(1) as u32;
            let slot_kinds = classify_slots(net);

            let arena_buf = gpu
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Arena Buffer"),
                    contents: bytemuck::cast_slice(&net.nodes),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                });

            let free_list_buf = gpu
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Free List Buffer"),
                    contents: bytemuck::cast_slice(&free_list_storage),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                });

            let slot_kind_buf = gpu
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Slot Kind Buffer"),
                    contents: bytemuck::cast_slice(&slot_kinds),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                });

            let initial_state = GpuState {
                active_nodes,
                interactions: 0,
                free_list_head: free_head,
                _padding: 0,
            };

            let state_buf = gpu
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("State Buffer"),
                    contents: bytemuck::cast_slice(&[initial_state]),
                    usage: wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::COPY_SRC
                        | wgpu::BufferUsages::COPY_DST,
                });

            let bind_group_layout = gpu.pipeline.get_bind_group_layout(0);
            let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Bind Group"),
                layout: &bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: arena_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: free_list_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: state_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: slot_kind_buf.as_entire_binding(),
                    },
                ],
            });

            let mut out_net = net.clone();
            let mut final_state = initial_state;
            let mut interactions_occurred = true;
            let mut max_iterations = 1000;

            while interactions_occurred && max_iterations > 0 {
                let pass_state = GpuState {
                    active_nodes: final_state.active_nodes,
                    interactions: 0,
                    free_list_head: final_state.free_list_head,
                    _padding: 0,
                };

                gpu.queue
                    .write_buffer(&state_buf, 0, bytemuck::cast_slice(&[pass_state]));

                let mut encoder = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: None,
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&gpu.pipeline);
                    cpass.set_bind_group(0, &bind_group, &[]);
                    let workgroups = (out_net.nodes.len() as u32 + 63) / 64;
                    cpass.dispatch_workgroups(workgroups, 1, 1);
                }

                let staging_state = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: std::mem::size_of::<GpuState>() as u64,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });

                encoder.copy_buffer_to_buffer(&state_buf, 0, &staging_state, 0, staging_state.size());
                gpu.queue.submit(Some(encoder.finish()));

                let state_slice = staging_state.slice(..);
                let (tx, rx) = std::sync::mpsc::channel();
                state_slice.map_async(wgpu::MapMode::Read, move |v| tx.send(v).unwrap());
                gpu.device.poll(wgpu::Maintain::Wait);
                rx.recv().unwrap().unwrap();

                let state_data = state_slice.get_mapped_range();
                let current_state: GpuState = bytemuck::cast_slice(&state_data)[0];
                drop(state_data);
                staging_state.unmap();

                if current_state.interactions == 0 {
                    interactions_occurred = false;
                } else {
                    final_state.interactions += current_state.interactions;
                    final_state.active_nodes = current_state.active_nodes;
                    final_state.free_list_head = current_state.free_list_head;
                    max_iterations -= 1;
                }
            }

            let gc_bind_group_layout = gpu.gc_pipeline.get_bind_group_layout(0);
            let gc_bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("GC Bind Group"),
                layout: &gc_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: arena_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: free_list_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: state_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: slot_kind_buf.as_entire_binding(),
                    },
                ],
            });

            let mut gc_encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("GC Encoder"),
                });
            {
                let mut gc_pass = gc_encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("GC Pass"),
                    timestamp_writes: None,
                });
                gc_pass.set_pipeline(&gpu.gc_pipeline);
                gc_pass.set_bind_group(0, &gc_bind_group, &[]);
                let workgroups = (out_net.nodes.len() as u32 + 63) / 64;
                gc_pass.dispatch_workgroups(workgroups, 1, 1);
            }
            gpu.queue.submit(Some(gc_encoder.finish()));

            let staging_arena = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (out_net.nodes.len() * std::mem::size_of::<Node>()) as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });

            let mut final_encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            final_encoder.copy_buffer_to_buffer(&arena_buf, 0, &staging_arena, 0, staging_arena.size());
            gpu.queue.submit(Some(final_encoder.finish()));

            let arena_slice = staging_arena.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            arena_slice.map_async(wgpu::MapMode::Read, move |v| tx.send(v).unwrap());
            gpu.device.poll(wgpu::Maintain::Wait);
            rx.recv().unwrap().unwrap();

            let arena_data = arena_slice.get_mapped_range();
            let final_nodes: Vec<Node> = bytemuck::cast_slice(&arena_data).to_vec();
            drop(arena_data);
            staging_arena.unmap();

            out_net.nodes = final_nodes;

            (out_net, final_state)
        })
    }

    /// Deterministic CPU mirror of `reduce.wgsl` (`main` + `cycle_gc`) for environments
    /// without a WGPU hardware adapter (also directly testable alongside GPU execution).
    pub fn execute_cpu_fallback(net: &GNet) -> (GNet, GpuState) {
        let mut out_net = net.clone();
        let arena_len = out_net.nodes.len();
        let mut slot_kinds = classify_slots(net);
        let mut total_interactions: u32 = 0;

        for _pass in 0..1000 {
            let mut pass_interactions: u32 = 0;
            for wire_idx in 0..arena_len {
                if slot_kinds[wire_idx] != KIND_WIRE {
                    continue;
                }
                let p1 = out_net.nodes[wire_idx].port1();
                let p2 = out_net.nodes[wire_idx].port2();
                if p1.0 == EMPTY_PORT || p2.0 == EMPTY_PORT {
                    continue;
                }
                let tag1 = p1.tag();
                let tag2 = p2.tag();

                // Wait-free linear TAG_VAR wire-slot deposit
                if (tag1 == TAG_VAR && tag2 != TAG_VAR) || (tag2 == TAG_VAR && tag1 != TAG_VAR) {
                    let (var_port, other_port) = if tag1 == TAG_VAR { (p1, p2) } else { (p2, p1) };
                    let v_slot = var_port.val() as usize;
                    if v_slot >= arena_len || v_slot == wire_idx {
                        continue;
                    }
                    if slot_kinds[v_slot] != KIND_VAR {
                        continue;
                    }
                    out_net.nodes[wire_idx] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                    slot_kinds[wire_idx] = KIND_FREE;
                    out_net.free_list.push(wire_idx as u32);
                    pass_interactions += 1;

                    let prev = out_net.nodes[v_slot].port1;
                    out_net.nodes[v_slot].port1 = other_port.0;
                    if prev != EMPTY_PORT {
                        out_net.nodes[v_slot].port2 = prev;
                        slot_kinds[v_slot] = KIND_WIRE;
                    }
                    continue;
                }

                if tag1 >= TAG_CON && tag2 >= TAG_CON {
                    let idx1 = p1.val() as usize;
                    let idx2 = p2.val() as usize;
                    if idx1 >= arena_len || idx2 >= arena_len || (idx1 == wire_idx && idx2 == wire_idx) {
                        continue;
                    }

                    if tag1 == tag2 {
                        out_net.nodes[wire_idx] =
                            Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                        slot_kinds[wire_idx] = KIND_FREE;
                        pass_interactions += 1;
                        let a1 = out_net.nodes[idx1].port1();
                        let a2 = out_net.nodes[idx1].port2();
                        let b1 = out_net.nodes[idx2].port1();
                        let b2 = out_net.nodes[idx2].port2();
                        out_net.nodes[idx1] = Node::new(a1, b1);
                        slot_kinds[idx1] = KIND_WIRE;
                        out_net.nodes[idx2] = Node::new(a2, b2);
                        slot_kinds[idx2] = KIND_WIRE;
                        out_net.free_list.push(wire_idx as u32);
                    } else if out_net.free_list.len() >= 9 {
                        pass_interactions += 1;
                        let n1 = out_net.free_list.pop().unwrap();
                        let n2 = out_net.free_list.pop().unwrap();
                        let n3 = out_net.free_list.pop().unwrap();
                        let n4 = out_net.free_list.pop().unwrap();
                        let v11 = out_net.free_list.pop().unwrap();
                        let v12 = out_net.free_list.pop().unwrap();
                        let v21 = out_net.free_list.pop().unwrap();
                        let v22 = out_net.free_list.pop().unwrap();
                        let w4 = out_net.free_list.pop().unwrap();

                        let a1 = out_net.nodes[idx1].port1();
                        let a2 = out_net.nodes[idx1].port2();
                        let b1 = out_net.nodes[idx2].port1();
                        let b2 = out_net.nodes[idx2].port2();

                        let empty_node = Node::new(Port(EMPTY_PORT), Port(EMPTY_PORT));
                        out_net.nodes[v11 as usize] = empty_node;
                        slot_kinds[v11 as usize] = KIND_VAR;
                        out_net.nodes[v12 as usize] = empty_node;
                        slot_kinds[v12 as usize] = KIND_VAR;
                        out_net.nodes[v21 as usize] = empty_node;
                        slot_kinds[v21 as usize] = KIND_VAR;
                        out_net.nodes[v22 as usize] = empty_node;
                        slot_kinds[v22 as usize] = KIND_VAR;

                        out_net.nodes[n1 as usize] =
                            Node::new(Port::new(TAG_VAR, v11), Port::new(TAG_VAR, v21));
                        slot_kinds[n1 as usize] = KIND_NODE;
                        out_net.nodes[n2 as usize] =
                            Node::new(Port::new(TAG_VAR, v12), Port::new(TAG_VAR, v22));
                        slot_kinds[n2 as usize] = KIND_NODE;
                        out_net.nodes[n3 as usize] =
                            Node::new(Port::new(TAG_VAR, v11), Port::new(TAG_VAR, v12));
                        slot_kinds[n3 as usize] = KIND_NODE;
                        out_net.nodes[n4 as usize] =
                            Node::new(Port::new(TAG_VAR, v21), Port::new(TAG_VAR, v22));
                        slot_kinds[n4 as usize] = KIND_NODE;

                        out_net.nodes[idx1] = Node::new(Port::new(tag2, n1), a1);
                        slot_kinds[idx1] = KIND_WIRE;
                        out_net.nodes[idx2] = Node::new(Port::new(tag2, n2), a2);
                        slot_kinds[idx2] = KIND_WIRE;
                        out_net.nodes[wire_idx] = Node::new(Port::new(tag1, n3), b1);
                        slot_kinds[wire_idx] = KIND_WIRE;
                        out_net.nodes[w4 as usize] = Node::new(Port::new(tag1, n4), b2);
                        slot_kinds[w4 as usize] = KIND_WIRE;
                    }
                } else if (tag1 >= TAG_CON && tag2 == TAG_NUM) || (tag2 >= TAG_CON && tag1 == TAG_NUM) {
                    let (op_tag, op_idx, num_val) = if tag1 >= TAG_CON {
                        (tag1, p1.val() as usize, p2.val())
                    } else {
                        (tag2, p2.val() as usize, p1.val())
                    };
                    if op_idx >= arena_len {
                        continue;
                    }
                    if op_tag == TAG_OPR {
                        pass_interactions += 1;
                        let a1 = out_net.nodes[op_idx].port1();
                        let a2 = out_net.nodes[op_idx].port2();
                        let res_val = if a1.tag() == TAG_NUM && a1.val() > 0 {
                            (num_val.wrapping_add(a1.val())) & 0x1FFF_FFFF
                        } else {
                            (num_val.wrapping_add(1)) & 0x1FFF_FFFF
                        };
                        out_net.nodes[wire_idx] =
                            Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                        slot_kinds[wire_idx] = KIND_FREE;
                        out_net.free_list.push(wire_idx as u32);
                        if is_active_or_var(a2) {
                            out_net.nodes[op_idx] = Node::new(a2, Port::new(TAG_NUM, res_val));
                            slot_kinds[op_idx] = KIND_WIRE;
                        } else {
                            out_net.nodes[op_idx] =
                                Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_NUM, res_val));
                            slot_kinds[op_idx] = KIND_NODE;
                        }
                    } else if op_tag == TAG_SWI {
                        pass_interactions += 1;
                        let z_branch = out_net.nodes[op_idx].port1();
                        let nz_branch = out_net.nodes[op_idx].port2();
                        if num_val == 0 {
                            if is_active_or_var(nz_branch) {
                                out_net.nodes[wire_idx] =
                                    Node::new(nz_branch, Port::new(TAG_ERA, 0));
                                slot_kinds[wire_idx] = KIND_WIRE;
                            } else {
                                out_net.nodes[wire_idx] =
                                    Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                                slot_kinds[wire_idx] = KIND_FREE;
                                out_net.free_list.push(wire_idx as u32);
                            }
                            out_net.nodes[op_idx] = Node::new(Port::new(TAG_ERA, 0), z_branch);
                            slot_kinds[op_idx] = KIND_NODE;
                        } else {
                            if is_active_or_var(z_branch) {
                                out_net.nodes[wire_idx] =
                                    Node::new(z_branch, Port::new(TAG_ERA, 0));
                                slot_kinds[wire_idx] = KIND_WIRE;
                            } else {
                                out_net.nodes[wire_idx] =
                                    Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                                slot_kinds[wire_idx] = KIND_FREE;
                                out_net.free_list.push(wire_idx as u32);
                            }
                            if is_active_or_var(nz_branch) {
                                out_net.nodes[op_idx] =
                                    Node::new(nz_branch, Port::new(TAG_NUM, num_val - 1));
                                slot_kinds[op_idx] = KIND_WIRE;
                            } else {
                                out_net.nodes[op_idx] =
                                    Node::new(Port::new(TAG_ERA, 0), nz_branch);
                                slot_kinds[op_idx] = KIND_NODE;
                            }
                        }
                    }
                } else if (tag1 >= TAG_CON && tag2 == TAG_ERA) || (tag2 >= TAG_CON && tag1 == TAG_ERA) {
                    let target_idx = if tag1 >= TAG_CON { p1.val() } else { p2.val() } as usize;
                    if target_idx >= arena_len {
                        continue;
                    }
                    let a1 = out_net.nodes[target_idx].port1();
                    let a2 = out_net.nodes[target_idx].port2();
                    pass_interactions += 1;

                    if is_active_or_var(a1) {
                        out_net.nodes[wire_idx] = Node::new(a1, Port::new(TAG_ERA, 0));
                        slot_kinds[wire_idx] = KIND_WIRE;
                    } else {
                        out_net.nodes[wire_idx] =
                            Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                        slot_kinds[wire_idx] = KIND_FREE;
                        out_net.free_list.push(wire_idx as u32);
                    }

                    if is_active_or_var(a2) {
                        out_net.nodes[target_idx] = Node::new(a2, Port::new(TAG_ERA, 0));
                        slot_kinds[target_idx] = KIND_WIRE;
                    } else {
                        out_net.nodes[target_idx] =
                            Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                        slot_kinds[target_idx] = KIND_FREE;
                        out_net.free_list.push(target_idx as u32);
                    }
                }
            }

            total_interactions += pass_interactions;
            if pass_interactions == 0 {
                break;
            }
        }

        // Multi-node disconnected Cycle Garbage Collection pass (exact mirror of `cycle_gc` in reduce.wgsl)
        const MAX_GC_ISLAND: usize = 32;
        for idx in 0..arena_len {
            if slot_kinds[idx] == KIND_FREE {
                continue;
            }
            let init_p1 = out_net.nodes[idx].port1();
            let init_p2 = out_net.nodes[idx].port2();
            if init_p1.0 == EMPTY_PORT
                || init_p2.0 == EMPTY_PORT
                || init_p1.tag() < TAG_CON
                || init_p2.tag() < TAG_CON
            {
                continue;
            }

            let mut visited: Vec<usize> = Vec::with_capacity(MAX_GC_ISLAND);
            visited.push(idx);
            let mut head = 0usize;
            let mut min_id = idx;
            let mut closed = true;

            while head < visited.len() {
                let cur = visited[head];
                head += 1;
                if slot_kinds[cur] == KIND_FREE {
                    closed = false;
                    break;
                }
                let cp1 = out_net.nodes[cur].port1();
                let cp2 = out_net.nodes[cur].port2();
                if cp1.0 == EMPTY_PORT
                    || cp2.0 == EMPTY_PORT
                    || cp1.tag() < TAG_CON
                    || cp2.tag() < TAG_CON
                {
                    closed = false;
                    break;
                }
                for nxt in [cp1.val() as usize, cp2.val() as usize] {
                    if nxt >= arena_len {
                        closed = false;
                        break;
                    }
                    if !visited.contains(&nxt) {
                        if visited.len() >= MAX_GC_ISLAND {
                            closed = false;
                            break;
                        }
                        visited.push(nxt);
                        if nxt < min_id {
                            min_id = nxt;
                        }
                    }
                }
                if !closed {
                    break;
                }
            }

            if !closed || idx != min_id {
                continue;
            }

            let mut has_external_ref = false;
            for other in 0..arena_len {
                if slot_kinds[other] == KIND_FREE || visited.contains(&other) {
                    continue;
                }
                let op1 = out_net.nodes[other].port1();
                let op2 = out_net.nodes[other].port2();
                if (op1.0 != EMPTY_PORT && op1.tag() >= TAG_CON && visited.contains(&(op1.val() as usize)))
                    || (op2.0 != EMPTY_PORT
                        && op2.tag() >= TAG_CON
                        && visited.contains(&(op2.val() as usize)))
                {
                    has_external_ref = true;
                    break;
                }
            }

            if !has_external_ref {
                for &member in &visited {
                    out_net.nodes[member] =
                        Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                    slot_kinds[member] = KIND_FREE;
                    out_net.free_list.push(member as u32);
                }
            }
        }

        let active_nodes = arena_len.saturating_sub(out_net.free_list.len()).max(1) as u32;
        let state = GpuState {
            active_nodes,
            interactions: total_interactions,
            free_list_head: out_net.free_list.len() as u32,
            _padding: 0,
        };
        (out_net, state)
    }
}
