use anyhow::Context;
use glam::UVec2;
use rend3::{
    graph::{NodeResourceUsage, RenderGraph, RenderTargetDescriptor, ViewportRect},
    types::SampleCount,
};
use rend3_test::{download_image, no_gpu_return, test_attr, TestRunner};
use wgpu::{Color, Extent3d, LoadOp, Operations, StoreOp, TextureFormat, TextureUsages};

/// Fills every layer of a render target with its own color and copies the layers next to each other.
#[test_attr]
pub async fn layered_render_target() -> anyhow::Result<()> {
    const COLORS: [Color; 2] = [Color::RED, Color::GREEN];

    let iad = no_gpu_return!(rend3::create_iad(None, None, None, None).await)
        .context("InstanceAdapterDevice creation failed")?;

    let runner = TestRunner::builder().iad(iad.clone()).build().await?;

    let layer_size = UVec2::new(32, 64);
    let output_size = UVec2::new(64, 64);
    let output_texture = iad.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: Extent3d { width: output_size.x, height: output_size.y, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        view_formats: &[],
    });

    runner.swap_instruction_buffers();
    let mut eval_output = runner.evaluate_instructions();

    let mut graph = RenderGraph::new();
    let output = graph.add_imported_render_target(&output_texture, 0..1, 0..1, ViewportRect::from_size(output_size));
    let layered = graph.add_render_target(RenderTargetDescriptor {
        label: None,
        resolution: layer_size,
        depth: COLORS.len() as u32,
        samples: SampleCount::One,
        mip_levels: Some(1),
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
    });

    for (layer, color) in (0..).zip(COLORS) {
        let mut builder = graph.add_node("Fill Layer");
        // Also an input, as with only an output the graph removes all nodes that wrote to the texture before.
        let target = builder.add_render_target(layered.set_layers(layer..layer + 1), NodeResourceUsage::InputOutput);
        builder.build(move |mut ctx| {
            let encoder = ctx.encoder_or_pass.take_encoder();
            encoder.borrow_mut().begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: ctx.graph_data.get_render_target(target),
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(color), store: StoreOp::Store },
                })],
                ..Default::default()
            });
        });
    }

    let mut builder = graph.add_node("Copy Layers");
    let source = builder.add_render_target(layered, NodeResourceUsage::Input);
    let destination = builder.add_render_target(output, NodeResourceUsage::Output);
    builder.build(move |mut ctx| {
        let encoder = ctx.encoder_or_pass.take_encoder();
        for layer in 0..COLORS.len() as u32 {
            let mut source = ctx.graph_data.get_render_target(source).texture().as_image_copy();
            source.origin.z = layer;
            let mut destination = ctx.graph_data.get_render_target(destination).texture().as_image_copy();
            destination.origin.x = layer * layer_size.x;

            encoder.borrow_mut().copy_texture_to_texture(
                source,
                destination,
                Extent3d { width: layer_size.x, height: layer_size.y, depth_or_array_layers: 1 },
            );
        }
    });

    graph.execute(&runner, &mut eval_output);

    let image = download_image(&runner, output_texture, output_size).await?;
    for (x, y, pixel) in image.enumerate_pixels() {
        let expected = if x < layer_size.x { [255, 0, 0, 255] } else { [0, 255, 0, 255] };
        assert_eq!(pixel.0, expected, "at {x}, {y}");
    }

    Ok(())
}
