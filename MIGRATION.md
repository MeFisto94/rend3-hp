# Migration

What code using rend3 has to change between versions. See the [changelog](CHANGELOG.md) for everything else.

## 0.23.1 to 0.30.0

The version follows wgpu, so this is the step from wgpu 23 to wgpu 30. rend3's own API only changes where wgpu forces it to.
Handles, materials, routines, the render graph and the `App` trait of `rend3-framework` stay the same.

### Dependencies

rend3 now exports the crates that have to match its own version: `rend3::wgpu`, `rend3::encase`, `rend3::glam` and
`rend3::wgpu_profiler`. Using those instead of own dependencies avoids mismatches. `#[derive(ShaderType)]` is the
exception, it needs `encase` in the `Cargo.toml` of the crate that uses it.

| Crate                             | Before | After                                                  |
|-----------------------------------|--------|--------------------------------------------------------|
| `wgpu`, `wgpu-types`              | 23     | 30                                                     |
| `wgpu-profiler`                   | 0.19   | 0.28                                                   |
| `encase`                          | 0.9, feature `glam` | 0.13, without the feature                 |
| `glam`                            | 0.28   | 0.33 (at least 0.33.9), feature `encase-013`           |
| `egui`, `egui-wgpu`, `egui-winit` | 0.30   | 0.38, `egui` needs the feature `default_fonts` for text |
| `winit`                           | 0.30   | 0.30 (at least 0.30.13)                                |
| Rust                              | 1.71   | 1.90, or 1.95 with `rend3-egui`                        |

The patch of `range-alloc` in `[patch.crates-io]` is no longer needed.

### rend3

| Before                                                   | After                                                        |
|----------------------------------------------------------|--------------------------------------------------------------|
| `rend3::types::SurfaceError`                             | `wgpu::CurrentSurfaceTexture`, no longer an error            |
| `OutputFrame::present()`                                 | `OutputFrame::present(&renderer.queue)`                      |
| `AllocationErrorScope<'a>`                               | `AllocationErrorScope`                                       |
| `MeshCreationError::ExceededMaximumBufferSize` with `u32` | with `u64`                                                  |
| `LimitType::PushConstantSize`                            | `LimitType::ImmediateSize`                                   |
| `LimitType::MaxInterStageShaderComponents`               | `LimitType::MaxInterStageShaderVariables`                    |
| `LimitType::{MinSubgroupSize, MaxSubgroupSize}`          | removed, not a limit any more                                |
| `Sorting { reason, order }`                              | `Sorting { reason, order, layer: 0 }`                        |
| `encase::StorageBuffer::new(&mut *mapping)`              | `encase::StorageBuffer::new(WriteOnlyBuffer(mapping.slice(..)))`, from `rend3::util::write_only` |

The GpuDriven profile no longer requires the features that rend3 doesn't use: push constants, multi draw indirect (count)
and SPIR-V passthrough. Applications that use them have to pass them to `create_iad` as `additional_features`. Devices
that only lacked one of these now get the GpuDriven profile by default.

### Shaders

| Before                                         | After                                                         |
|------------------------------------------------|---------------------------------------------------------------|
| `binding_array` just works                     | needs `enable wgpu_binding_array;` at the start of the shader |

Browsers don't know that extension. Shaders for both profiles need it within `{{#if (eq profile "GpuDriven")}}`, see
`opaque.wgsl`.

### wgpu, for own routines

| Before                                               | After                                                         |
|------------------------------------------------------|---------------------------------------------------------------|
| `bind_group_layouts: &[&bgl]`                        | `bind_group_layouts: &[Some(&bgl)]`                           |
| `push_constant_ranges: &[]`                          | `immediate_size: 0`                                           |
| `multiview: None` in pipelines                       | `multiview_mask: None`                                        |
| `RenderPassDescriptor { .. }`                        | additionally `multiview_mask: None`                           |
| `RenderPassColorAttachment { .. }`                   | additionally `depth_slice: None`                              |
| `depth_write_enabled: true`, `depth_compare: compare` | `depth_write_enabled: Some(true)`, `depth_compare: Some(compare)` |
| `mipmap_filter: FilterMode::Linear`                  | `mipmap_filter: MipmapFilterMode::Linear`                     |
| `ImageCopyTexture`, `ImageCopyBuffer`                | `TexelCopyTextureInfo`, `TexelCopyBufferInfo`                 |
| `ImageDataLayout`                                    | `TexelCopyBufferLayout`                                       |
| `slice.get_mapped_range_mut()`                       | `slice.get_mapped_range_mut()?`, and it can only be written   |
| `device.poll(Maintain::Wait)`                        | `device.poll(PollType::wait_indefinitely())?`                 |
| `request_device(&desc, None)`                        | `request_device(&desc)`                                       |
| `instance.enumerate_adapters(..)`                    | `instance.enumerate_adapters(..).await`                       |
| `surface_texture.present()`                          | `queue.present(surface_texture)`                              |
| `profiler.begin_query(label, encoder, device)`       | `profiler.begin_query(label, encoder)`                        |

### encase, glam and egui

| Before                                      | After                                                             |
|---------------------------------------------|-------------------------------------------------------------------|
| `#[size(runtime)]`                          | `#[shader(size(runtime))]`                                        |
| `Mat4::orthographic_lh(..)`                 | `glam::camera::lh::proj::directx::orthographic(..)`               |
| `Mat4::perspective_infinite_reverse_lh(..)` | `glam::camera::lh::proj::directx::perspective_infinite_reverse(..)` |
| `Mat4::look_at_lh(..)`                      | `glam::camera::lh::view::look_at_mat4(..)`                        |
| `egui::ImageButton::new(image)`             | `egui::Button::image(image)`                                      |

The functions of `Mat4` still work but are deprecated. The right-handed ones are in `glam::camera::rh`.

In debug builds, egui panics when a `TexturesDelta` is dropped without being applied. Frames that don't draw the output
of egui have to keep it for the next frame or `clear` it.
