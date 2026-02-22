/// Hello-compute: doubles an array of u32s on the GPU.
///
/// Demonstrates the full roundtrip: CPU data → GPU buffer → compute shader
/// → readback to CPU. Run with:
///
///     cargo run -p xtkit-pipeline --example hello_compute
use xtkit_pipeline::GpuContext;

fn main() {
    let ctx = pollster::block_on(GpuContext::new()).expect("Failed to get GPU");

    // Input data
    let input: Vec<u32> = (1..=16).collect();
    let input_bytes = bytemuck::cast_slice::<u32, u8>(&input);
    let size = input_bytes.len() as u64;

    // GPU buffer: storage + copy_src (for readback) + copy_dst (for upload)
    let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("data"),
        size,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    ctx.queue.write_buffer(&buffer, 0, input_bytes);

    // Staging buffer for readback (map_read + copy_dst)
    let staging = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("staging"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    // Load shader
    let shader = ctx
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("double"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../src/shaders/double.wgsl").into()),
        });

    // Bind group layout + pipeline
    let bind_group_layout = ctx
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("double"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

    let pipeline_layout = ctx
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("double"),
            bind_group_layouts: &[&bind_group_layout],
            immediate_size: 0,
        });

    let pipeline = ctx
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("double"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

    // Bind group
    let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("double"),
        layout: &bind_group_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });

    // Encode + dispatch
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("double"),
        });

    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("double"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        // 256 threads per workgroup, ceil(len / 256) workgroups
        let workgroups = (input.len() as u32 + 255) / 256;
        pass.dispatch_workgroups(workgroups, 1, 1);
    }

    // Copy result to staging buffer
    encoder.copy_buffer_to_buffer(&buffer, 0, &staging, 0, size);
    ctx.queue.submit([encoder.finish()]);

    // Map staging buffer and read back
    let slice = staging.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| {
        result.expect("Failed to map staging buffer");
    });
    ctx.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();

    let mapped = slice.get_mapped_range();
    let output: &[u32] = bytemuck::cast_slice(&mapped);

    println!("input:  {:?}", input);
    println!("output: {:?}", output);

    // Verify
    for (i, (&inp, &out)) in input.iter().zip(output.iter()).enumerate() {
        assert_eq!(out, inp * 2, "mismatch at index {i}: {inp} * 2 != {out}");
    }
    println!("all correct");
}
