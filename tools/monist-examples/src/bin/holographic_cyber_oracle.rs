use monist_comb::backend::request_wgpu_device;
use monist_comb::comblib::vsa_embed::{Codebook, HDCVector};
use rand::RngExt;
use std::borrow::Cow;
use std::collections::HashSet;
use std::time::Instant;
use wgpu::util::DeviceExt;

struct LegacySIEM;

impl LegacySIEM {
    fn process(&self, _event: &str) {}
}

const D: usize = 10000;

fn main() {
    pollster::block_on(run_gpu_pipeline());
}

async fn run_gpu_pipeline() {
    println!("============================================================");
    println!("=== Compute Handoff: Holographic Telemetry Oracle        ===");
    println!("=== Domain: Cybersecurity & Threat Hunting               ===");
    println!("=== Mode: WGPU Matrix Processing with CPU Fallback       ===");
    println!("============================================================\n");

    let mut codebook = Codebook::new();
    let siem = LegacySIEM;
    let mut rng = rand::rng();

    // 1. Define normal verified traffic profiles and build a single baseline superposition
    let num_normal_baselines = 1000;
    println!("Calibrating Holographic Space (Shadow Baseline)");
    println!("Generating {} normal traffic baselines...", num_normal_baselines);

    let mut normal_traffic_keys = Vec::with_capacity(num_normal_baselines);
    let mut baseline_superposition = HDCVector::new();

    for i in 0..num_normal_baselines {
        let ip = format!("IP:10.0.{}.{}->Port:{}", i / 256, i % 256, 443 + (i % 10));
        let vec = HDCVector::random_basis();
        baseline_superposition = baseline_superposition.superpose(&vec);
        codebook.insert(ip.clone(), vec);
        normal_traffic_keys.push(ip);
    }

    let num_batches = 3000;
    let events_per_batch = 150;
    let anomaly_probability = 0.005;

    println!("Generating Bulk Telemetry...");
    println!("Total Batches: {}", num_batches);
    println!("Events per Batch: {}", events_per_batch);
    println!("Total Events: {}", num_batches * events_per_batch);

    let num_anomalies = 100;
    let mut anomaly_keys = Vec::with_capacity(num_anomalies);
    for i in 0..num_anomalies {
        let ip = format!("IP:192.168.100.{}->Port:4444", i);
        let vec = HDCVector::random_basis();
        codebook.insert(ip.clone(), vec);
        anomaly_keys.push(ip);
    }

    let mut batches = Vec::with_capacity(num_batches);
    for _ in 0..num_batches {
        let mut batch = Vec::with_capacity(events_per_batch);
        for _ in 0..events_per_batch {
            if rng.random_bool(anomaly_probability) {
                let idx = rng.random_range(0..num_anomalies);
                batch.push(anomaly_keys[idx].clone());
            } else {
                let idx = rng.random_range(0..num_normal_baselines);
                batch.push(normal_traffic_keys[idx].clone());
            }
        }
        batches.push(batch);
    }

    println!("\nCPU: Streaming telemetry & blind baseline vector subtraction (no label lookup)...");
    let mut superposed_anomalies = Vec::with_capacity(num_batches);
    let expected_baseline_scale = (events_per_batch as f32) / (num_normal_baselines as f32);
    let mut scaled_baseline = HDCVector::new();
    for d in 0..D {
        scaled_baseline.values[d] = baseline_superposition.values[d] * expected_baseline_scale;
    }

    let cpu_start = Instant::now();
    for batch in &batches {
        let mut batch_vector = HDCVector::new();
        for traffic in batch {
            if let Some(v) = codebook.vectors.get(traffic) {
                batch_vector = batch_vector.superpose(v);
            }
        }
        // Pure vector-space baseline exclusion without inspecting ground-truth labels
        let anomalous_signal = batch_vector.holographic_exclusion_query(&scaled_baseline);
        superposed_anomalies.push(anomalous_signal);
    }
    println!("  -> CPU Pre-processing & Subtraction took {:.2?}", cpu_start.elapsed());

    println!("\nVRAM Handoff: Parallel Dot Products against Anomaly Codebook (SIC Bridge)...");
    let gpu_start = Instant::now();

    let num_codebook = anomaly_keys.len();
    let codebook_keys = anomaly_keys.clone();
    let mut flat_codebook = Vec::with_capacity(num_codebook * D);
    for k in &codebook_keys {
        flat_codebook.extend_from_slice(&codebook.vectors[k].values);
    }

    let mut flat_batches = Vec::with_capacity(num_batches * D);
    for v in &superposed_anomalies {
        flat_batches.extend_from_slice(&v.values);
    }

    let output_size = num_batches * num_codebook;
    let result: Vec<f32> = if let Some((info, device, queue)) = request_wgpu_device().await {
        println!("  -> Using WGPU device: {} ({:?})", info.name, info.backend);
        let flat_output = vec![0.0f32; output_size];

        let codebook_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Codebook Buffer"),
            contents: bytemuck::cast_slice(&flat_codebook),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let batches_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Batches Buffer"),
            contents: bytemuck::cast_slice(&flat_batches),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let output_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Output Buffer"),
            contents: bytemuck::cast_slice(&flat_output),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });

        let uniform_data: [u32; 4] = [num_batches as u32, num_codebook as u32, D as u32, 0];
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Uniform Buffer"),
            contents: bytemuck::cast_slice(&uniform_data),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let shader_src = r#"
            @group(0) @binding(0) var<storage, read> codebook: array<f32>;
            @group(0) @binding(1) var<storage, read> batches: array<f32>;
            @group(0) @binding(2) var<storage, read_write> output: array<f32>;
            @group(0) @binding(3) var<uniform> params: vec4<u32>;

            @compute @workgroup_size(16, 16)
            fn main(@builtin(global_invocation_id) global_id: vec3<u32>) {
                let batch_idx = global_id.x;
                let codebook_idx = global_id.y;

                let num_batches = params.x;
                let num_codebook = params.y;
                let dim = params.z;

                if (batch_idx >= num_batches || codebook_idx >= num_codebook) {
                    return;
                }

                var sum: f32 = 0.0;
                let b_offset = batch_idx * dim;
                let c_offset = codebook_idx * dim;

                for (var i: u32 = 0u; i < dim; i = i + 1u) {
                    sum = sum + (batches[b_offset + i] * codebook[c_offset + i]);
                }

                output[batch_idx * num_codebook + codebook_idx] = sum;
            }
        "#;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("SIC Dot Product Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(shader_src)),
        });

        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("SIC Pipeline"),
            layout: None,
            module: &shader,
            entry_point: "main",
        });

        let bind_group_layout = pipeline.get_bind_group_layout(0);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("SIC Bind Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: codebook_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: batches_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: output_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: uniform_buf.as_entire_binding() },
            ],
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: None,
                timestamp_writes: None,
            });
            cpass.set_pipeline(&pipeline);
            cpass.set_bind_group(0, &bind_group, &[]);
            let wg_x = (num_batches as u32 + 15) / 16;
            let wg_y = (num_codebook as u32 + 15) / 16;
            cpass.dispatch_workgroups(wg_x, wg_y, 1);
        }

        let staging_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (output_size * std::mem::size_of::<f32>()) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        encoder.copy_buffer_to_buffer(&output_buf, 0, &staging_buf, 0, staging_buf.size());
        queue.submit(Some(encoder.finish()));

        let buf_slice = staging_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        buf_slice.map_async(wgpu::MapMode::Read, move |v| tx.send(v).unwrap());
        device.poll(wgpu::Maintain::Wait);
        rx.recv().unwrap().unwrap();

        let data = buf_slice.get_mapped_range();
        let out: Vec<f32> = bytemuck::cast_slice(&data).to_vec();
        drop(data);
        staging_buf.unmap();
        out
    } else {
        println!("  -> No WGPU adapter available; falling back to deterministic CPU dot products.");
        let mut out = vec![0.0f32; output_size];
        for b in 0..num_batches {
            let b_slice = &flat_batches[b * D..(b + 1) * D];
            for c in 0..num_codebook {
                let c_slice = &flat_codebook[c * D..(c + 1) * D];
                let mut sum = 0.0f32;
                for i in 0..D {
                    sum += b_slice[i] * c_slice[i];
                }
                out[b * num_codebook + c] = sum;
            }
        }
        out
    };

    println!("  -> Dot-Product Scoring took {:.2?}", gpu_start.elapsed());

    // Evaluate recovered anomaly scores strictly from vector inner products (no normal_set lookup)
    let mut total_dropped = 0;
    let mut total_anomalies_sent = 0;

    let eval_start = Instant::now();
    for (b_idx, batch) in batches.iter().enumerate() {
        let out_offset = b_idx * num_codebook;
        let mut recovered_set = HashSet::new();

        for (c_idx, key) in codebook_keys.iter().enumerate() {
            let sim = result[out_offset + c_idx];
            if sim > 0.45 {
                recovered_set.insert(key.clone());
            }
        }

        for traffic in batch {
            if recovered_set.contains(traffic) {
                siem.process(traffic);
                total_anomalies_sent += 1;
            } else {
                total_dropped += 1;
            }
        }
    }

    println!("  -> Results Evaluation took {:.2?}", eval_start.elapsed());

    println!("\n=== Bulk Holographic Sieving Summary ===");
    println!("Total Processing Time: {:.2?}", cpu_start.elapsed());
    println!("Total Ingested Events: {}", num_batches * events_per_batch);
    println!("Dropped via Holographic Exclusion: {}", total_dropped);
    println!("Flagged as Anomalies: {}", total_anomalies_sent);
}
