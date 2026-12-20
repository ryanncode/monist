use crate::ast::{GNet, Node, Port, TAG_CON, TAG_ERA, TAG_NUM, TAG_OPR, TAG_SWI};
use bytemuck::{Pod, Zeroable};
use std::borrow::Cow;
use wgpu::util::DeviceExt;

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
    /// without a WGPU hardware adapter.
    fn execute_cpu_fallback(net: &GNet) -> (GNet, GpuState) {
        let mut out_net = net.clone();
        let arena_len = out_net.nodes.len();
        let mut total_interactions: u32 = 0;

        for _pass in 0..1000 {
            let mut pass_interactions: u32 = 0;
            for wire_idx in 0..arena_len {
                let p1 = out_net.nodes[wire_idx].port1();
                let p2 = out_net.nodes[wire_idx].port2();
                let tag1 = p1.tag();
                let tag2 = p2.tag();

                if tag1 >= TAG_CON && tag2 >= TAG_CON {
                    let idx1 = p1.val() as usize;
                    let idx2 = p2.val() as usize;
                    if idx1 >= arena_len || idx2 >= arena_len || (idx1 == wire_idx && idx2 == wire_idx) {
                        continue;
                    }
                    out_net.nodes[wire_idx] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                    pass_interactions += 1;

                    if tag1 == tag2 {
                        let a1 = out_net.nodes[idx1].port1();
                        let a2 = out_net.nodes[idx1].port2();
                        let b1 = out_net.nodes[idx2].port1();
                        let b2 = out_net.nodes[idx2].port2();
                        out_net.nodes[idx1] = Node::new(a1, b1);
                        out_net.nodes[idx2] = Node::new(a2, b2);
                        out_net.free_list.push(wire_idx as u32);
                    } else if out_net.free_list.len() >= 4 {
                        let n1 = out_net.free_list.pop().unwrap();
                        let n2 = out_net.free_list.pop().unwrap();
                        let n3 = out_net.free_list.pop().unwrap();
                        let n4 = out_net.free_list.pop().unwrap();
                        out_net.nodes[n1 as usize] = Node::new(Port::new(tag2, n3), Port::new(tag2, n4));
                        out_net.nodes[n2 as usize] = Node::new(Port::new(tag2, n3), Port::new(tag2, n4));
                        out_net.nodes[n3 as usize] = Node::new(Port::new(tag1, n1), Port::new(tag1, n2));
                        out_net.nodes[n4 as usize] = Node::new(Port::new(tag1, n1), Port::new(tag1, n2));
                        out_net.nodes[idx1] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                        out_net.nodes[idx2] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                        out_net.free_list.push(idx1 as u32);
                        out_net.free_list.push(idx2 as u32);
                        out_net.free_list.push(wire_idx as u32);
                    }
                } else if tag1 >= TAG_CON && tag2 == TAG_NUM {
                    let idx1 = p1.val() as usize;
                    let num_val = p2.val();
                    if idx1 >= arena_len {
                        continue;
                    }
                    out_net.nodes[wire_idx] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                    if tag1 == TAG_OPR {
                        pass_interactions += 1;
                        out_net.nodes[idx1] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_NUM, num_val + 1));
                        out_net.free_list.push(wire_idx as u32);
                    } else if tag1 == TAG_SWI {
                        pass_interactions += 1;
                        out_net.nodes[idx1] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                        out_net.free_list.push(wire_idx as u32);
                    }
                } else if tag2 >= TAG_CON && tag1 == TAG_NUM {
                    let idx2 = p2.val() as usize;
                    let num_val = p1.val();
                    if idx2 >= arena_len {
                        continue;
                    }
                    out_net.nodes[wire_idx] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                    if tag2 == TAG_OPR {
                        pass_interactions += 1;
                        out_net.nodes[idx2] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_NUM, num_val + 1));
                        out_net.free_list.push(wire_idx as u32);
                    } else if tag2 == TAG_SWI {
                        pass_interactions += 1;
                        out_net.nodes[idx2] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                        out_net.free_list.push(wire_idx as u32);
                    }
                } else if (tag1 >= TAG_CON && tag2 == TAG_ERA) || (tag2 >= TAG_CON && tag1 == TAG_ERA) {
                    let target_idx = if tag1 >= TAG_CON { p1.val() } else { p2.val() } as usize;
                    if target_idx >= arena_len {
                        continue;
                    }
                    out_net.nodes[wire_idx] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                    out_net.nodes[target_idx] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                    pass_interactions += 1;
                    out_net.free_list.push(target_idx as u32);
                    out_net.free_list.push(wire_idx as u32);
                }
            }

            total_interactions += pass_interactions;
            if pass_interactions == 0 {
                break;
            }
        }

        // Cycle Garbage Collection pass (mirrors `cycle_gc` in reduce.wgsl)
        for idx in 0..arena_len {
            let p1 = out_net.nodes[idx].port1();
            let p2 = out_net.nodes[idx].port2();
            if p1.tag() >= TAG_CON
                && p2.tag() >= TAG_CON
                && p1.val() as usize == idx
                && p2.val() as usize == idx
            {
                out_net.nodes[idx] = Node::new(Port::new(TAG_ERA, 0), Port::new(TAG_ERA, 0));
                out_net.free_list.push(idx as u32);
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
