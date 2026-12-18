<!-- Fuente: https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Device.html
     Descargado: 2026-12-18. HTML convertido a Markdown (solo documentación). -->

[wgpu_hal](../index.html)::[vulkan](index.html)

# Struct Device Copy item path

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#558-569)

    pub struct Device { /* private fields */ }

Available on **`vulkan`** only.

## Implementations§

[Source](../../src/wgpu_hal/vulkan/device.rs.html#286-982)§

### impl [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#296-318)

#### pub unsafe fn texture_from_raw( &self, vk_image: [Image](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/vk/definitions/struct.Image.html "struct ash::vk::definitions::Image"), desc: &[TextureDescriptor](../struct.TextureDescriptor.html "struct wgpu_hal::TextureDescriptor")<'_>, drop_callback: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[DropCallback](../type.DropCallback.html "type wgpu_hal::DropCallback")>, memory: [TextureMemory](enum.TextureMemory.html "enum wgpu_hal::vulkan::TextureMemory"), ) -> [Texture](struct.Texture.html "struct wgpu_hal::vulkan::Texture")

##### §Safety

  * `vk_image` must be created respecting `desc`
  * If `drop_callback` is [`None`](https://doc.rust-lang.org/nightly/core/option/enum.Option.html#variant.None "variant core::option::Option::None"), wgpu-hal will take ownership of `vk_image`. If `drop_callback` is [`Some`](https://doc.rust-lang.org/nightly/core/option/enum.Option.html#variant.Some "variant core::option::Option::Some"), `vk_image` must be valid until the callback is called.
  * If the `ImageCreateFlags` does not contain `MUTABLE_FORMAT`, the `view_formats` of `desc` must be empty.
  * If `memory` is not [`super::TextureMemory::External`](enum.TextureMemory.html#variant.External "variant wgpu_hal::vulkan::TextureMemory::External"), wgpu-hal will take ownership of the memory (which is presumed to back `vk_image`). Otherwise, the memory must remain valid until `drop_callback` is called.

[Source](../../src/wgpu_hal/vulkan/device.rs.html#525-604)

#### pub unsafe fn texture_from_dmabuf_fd( &self, fd: [OwnedFd](https://doc.rust-lang.org/nightly/std/os/fd/owned/struct.OwnedFd.html "struct std::os::fd::owned::OwnedFd"), desc: &[TextureDescriptor](../struct.TextureDescriptor.html "struct wgpu_hal::TextureDescriptor")<'_>, drm_modifier: [u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html), stride: [u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html), offset: [u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Texture](struct.Texture.html "struct wgpu_hal::vulkan::Texture"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

Available on **Unix** only.

Import a DMA-buf as a texture. Currently only supports single-plane DMA-bufs.

##### §Safety

  * Requires `VULKAN_EXTERNAL_MEMORY_DMA_BUF` feature (implies VK_EXT_external_memory_dma_buf and VK_EXT_image_drm_format_modifier)
  * The `fd` must be a valid DMA-buf file descriptor matching `desc`
  * On success, Vulkan takes ownership of the file descriptor. On failure, the file descriptor is closed.
  * The `drm_modifier`, `stride`, and `offset` must match the DMA-buf layout

[Source](../../src/wgpu_hal/vulkan/device.rs.html#818-820)

#### pub fn queue_family_index(&self) -> [u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html)

Returns the queue family index of the device’s internal queue.

This is useful for constructing memory barriers needed for queue family ownership transfer when external memory is involved (from/to `VK_QUEUE_FAMILY_EXTERNAL_KHR` and `VK_QUEUE_FAMILY_FOREIGN_EXT` for example).

[Source](../../src/wgpu_hal/vulkan/device.rs.html#822-824)

#### pub fn queue_index(&self) -> [u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#826-828)

#### pub fn raw_device(&self) -> &[Device](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/device/struct.Device.html "struct ash::device::Device")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#830-832)

#### pub fn raw_physical_device(&self) -> [PhysicalDevice](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/vk/definitions/struct.PhysicalDevice.html "struct ash::vk::definitions::PhysicalDevice")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#834-836)

#### pub fn raw_queue(&self) -> [Queue](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/vk/definitions/struct.Queue.html "struct ash::vk::definitions::Queue")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#838-840)

#### pub fn enabled_device_extensions(&self) -> &[&'static [CStr](https://doc.rust-lang.org/nightly/core/ffi/c_str/struct.CStr.html "struct core::ffi::c_str::CStr")]

[Source](../../src/wgpu_hal/vulkan/device.rs.html#842-844)

#### pub fn shared_instance(&self) -> &[InstanceShared](struct.InstanceShared.html "struct wgpu_hal::vulkan::InstanceShared")

## Trait Implementations§

[Source](../../src/wgpu_hal/vulkan/device.rs.html#984-3026)§

### impl [Device](../trait.Device.html "trait wgpu_hal::Device") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#985)§

#### type [A](../trait.Device.html#associatedtype.A) = [Api](struct.Api.html "struct wgpu_hal::vulkan::Api")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#987-1072)§

#### unsafe fn [create_buffer](../trait.Device.html#tymethod.create_buffer)( &self, desc: &[BufferDescriptor](../struct.BufferDescriptor.html "struct wgpu_hal::BufferDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

Creates a new buffer. [Read more](../trait.Device.html#tymethod.create_buffer)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1073-1101)§

#### unsafe fn [destroy_buffer](../trait.Device.html#tymethod.destroy_buffer)(&self, buffer: [Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer"))

Free `buffer` and any GPU resources it owns. [Read more](../trait.Device.html#tymethod.destroy_buffer)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1103-1105)§

#### unsafe fn [add_raw_buffer](../trait.Device.html#tymethod.add_raw_buffer)(&self, _buffer: &[Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer"))

A hook for when a wgpu-core buffer is created from a raw wgpu-hal buffer.

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1107-1132)§

#### unsafe fn [map_buffer](../trait.Device.html#tymethod.map_buffer)( &self, buffer: &[Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer"), range: [MemoryRange](../type.MemoryRange.html "type wgpu_hal::MemoryRange"), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[BufferMapping](../struct.BufferMapping.html "struct wgpu_hal::BufferMapping"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

Return a pointer to CPU memory mapping the contents of `buffer`. [Read more](../trait.Device.html#tymethod.map_buffer)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1134-1143)§

#### unsafe fn [unmap_buffer](../trait.Device.html#tymethod.unmap_buffer)(&self, buffer: &[Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer"))

Remove the mapping established by the last call to [`Device::map_buffer`](../trait.Device.html#tymethod.map_buffer "method wgpu_hal::Device::map_buffer"). [Read more](../trait.Device.html#tymethod.unmap_buffer)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1145-1159)§

#### unsafe fn [flush_mapped_ranges](../trait.Device.html#tymethod.flush_mapped_ranges)<I>(&self, buffer: &[Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer"), ranges: I)

where I: [Iterator](https://doc.rust-lang.org/nightly/core/iter/traits/iterator/trait.Iterator.html "trait core::iter::traits::iterator::Iterator")<Item = [MemoryRange](../type.MemoryRange.html "type wgpu_hal::MemoryRange")>,

Indicate that CPU writes to mapped buffer memory should be made visible to the GPU. [Read more](../trait.Device.html#tymethod.flush_mapped_ranges)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1160-1174)§

#### unsafe fn [invalidate_mapped_ranges](../trait.Device.html#tymethod.invalidate_mapped_ranges)<I>(&self, buffer: &[Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer"), ranges: I)

where I: [Iterator](https://doc.rust-lang.org/nightly/core/iter/traits/iterator/trait.Iterator.html "trait core::iter::traits::iterator::Iterator")<Item = [MemoryRange](../type.MemoryRange.html "type wgpu_hal::MemoryRange")>,

Indicate that GPU writes to mapped buffer memory should be made visible to the CPU. [Read more](../trait.Device.html#tymethod.invalidate_mapped_ranges)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1176-1230)§

#### unsafe fn [create_texture](../trait.Device.html#tymethod.create_texture)( &self, desc: &[TextureDescriptor](../struct.TextureDescriptor.html "struct wgpu_hal::TextureDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Texture](struct.Texture.html "struct wgpu_hal::vulkan::Texture"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

Creates a new texture. [Read more](../trait.Device.html#tymethod.create_texture)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1232-1252)§

#### unsafe fn [destroy_texture](../trait.Device.html#tymethod.destroy_texture)(&self, texture: [Texture](struct.Texture.html "struct wgpu_hal::vulkan::Texture"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1254-1256)§

#### unsafe fn [add_raw_texture](../trait.Device.html#tymethod.add_raw_texture)(&self, _texture: &[Texture](struct.Texture.html "struct wgpu_hal::vulkan::Texture"))

A hook for when a wgpu-core texture is created from a raw wgpu-hal texture.

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1258-1303)§

#### unsafe fn [create_texture_view](../trait.Device.html#tymethod.create_texture_view)( &self, texture: &[Texture](struct.Texture.html "struct wgpu_hal::vulkan::Texture"), desc: &[TextureViewDescriptor](../struct.TextureViewDescriptor.html "struct wgpu_hal::TextureViewDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[TextureView](struct.TextureView.html "struct wgpu_hal::vulkan::TextureView"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1304-1308)§

#### unsafe fn [destroy_texture_view](../trait.Device.html#tymethod.destroy_texture_view)(&self, view: [TextureView](struct.TextureView.html "struct wgpu_hal::vulkan::TextureView"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1310-1361)§

#### unsafe fn [create_sampler](../trait.Device.html#tymethod.create_sampler)( &self, desc: &[SamplerDescriptor](../struct.SamplerDescriptor.html "struct wgpu_hal::SamplerDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Sampler](struct.Sampler.html "struct wgpu_hal::vulkan::Sampler"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1362-1370)§

#### unsafe fn [destroy_sampler](../trait.Device.html#tymethod.destroy_sampler)(&self, sampler: [Sampler](struct.Sampler.html "struct wgpu_hal::vulkan::Sampler"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1372-1404)§

#### unsafe fn [create_command_encoder](../trait.Device.html#tymethod.create_command_encoder)( &self, desc: &[CommandEncoderDescriptor](../struct.CommandEncoderDescriptor.html "struct wgpu_hal::CommandEncoderDescriptor")<'_, [Queue](struct.Queue.html "struct wgpu_hal::vulkan::Queue")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[CommandEncoder](struct.CommandEncoder.html "struct wgpu_hal::vulkan::CommandEncoder"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

Create a fresh [`CommandEncoder`](../trait.CommandEncoder.html "trait wgpu_hal::CommandEncoder"). [Read more](../trait.Device.html#tymethod.create_command_encoder)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1406-1545)§

#### unsafe fn [create_bind_group_layout](../trait.Device.html#tymethod.create_bind_group_layout)( &self, desc: &[BindGroupLayoutDescriptor](../struct.BindGroupLayoutDescriptor.html "struct wgpu_hal::BindGroupLayoutDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[BindGroupLayout](struct.BindGroupLayout.html "struct wgpu_hal::vulkan::BindGroupLayout"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

Creates a bind group layout.

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1546-1558)§

#### unsafe fn [destroy_bind_group_layout](../trait.Device.html#tymethod.destroy_bind_group_layout)(&self, bg_layout: [BindGroupLayout](struct.BindGroupLayout.html "struct wgpu_hal::vulkan::BindGroupLayout"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1560-1634)§

#### unsafe fn [create_pipeline_layout](../trait.Device.html#tymethod.create_pipeline_layout)( &self, desc: &[PipelineLayoutDescriptor](../struct.PipelineLayoutDescriptor.html "struct wgpu_hal::PipelineLayoutDescriptor")<'_, [BindGroupLayout](struct.BindGroupLayout.html "struct wgpu_hal::vulkan::BindGroupLayout")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[PipelineLayout](struct.PipelineLayout.html "struct wgpu_hal::vulkan::PipelineLayout"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1635-1643)§

#### unsafe fn [destroy_pipeline_layout](../trait.Device.html#tymethod.destroy_pipeline_layout)(&self, pipeline_layout: [PipelineLayout](struct.PipelineLayout.html "struct wgpu_hal::vulkan::PipelineLayout"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1645-1847)§

#### unsafe fn [create_bind_group](../trait.Device.html#tymethod.create_bind_group)( &self, desc: &[BindGroupDescriptor](../struct.BindGroupDescriptor.html "struct wgpu_hal::BindGroupDescriptor")<'_, [BindGroupLayout](struct.BindGroupLayout.html "struct wgpu_hal::vulkan::BindGroupLayout"), [Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer"), [Sampler](struct.Sampler.html "struct wgpu_hal::vulkan::Sampler"), [TextureView](struct.TextureView.html "struct wgpu_hal::vulkan::TextureView"), [AccelerationStructure](struct.AccelerationStructure.html "struct wgpu_hal::vulkan::AccelerationStructure")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[BindGroup](struct.BindGroup.html "struct wgpu_hal::vulkan::BindGroup"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1849-1853)§

#### unsafe fn [destroy_bind_group](../trait.Device.html#tymethod.destroy_bind_group)(&self, group: [BindGroup](struct.BindGroup.html "struct wgpu_hal::vulkan::BindGroup"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1855-1914)§

#### unsafe fn [create_shader_module](../trait.Device.html#tymethod.create_shader_module)( &self, desc: &[ShaderModuleDescriptor](../struct.ShaderModuleDescriptor.html "struct wgpu_hal::ShaderModuleDescriptor")<'_>, shader: [ShaderInput](../enum.ShaderInput.html "enum wgpu_hal::ShaderInput")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[ShaderModule](enum.ShaderModule.html "enum wgpu_hal::vulkan::ShaderModule"), [ShaderError](../enum.ShaderError.html "enum wgpu_hal::ShaderError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1916-1925)§

#### unsafe fn [destroy_shader_module](../trait.Device.html#tymethod.destroy_shader_module)(&self, module: [ShaderModule](enum.ShaderModule.html "enum wgpu_hal::vulkan::ShaderModule"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#1927-2219)§

#### unsafe fn [create_render_pipeline](../trait.Device.html#tymethod.create_render_pipeline)( &self, desc: &[RenderPipelineDescriptor](../struct.RenderPipelineDescriptor.html "struct wgpu_hal::RenderPipelineDescriptor")<'_, [PipelineLayout](struct.PipelineLayout.html "struct wgpu_hal::vulkan::PipelineLayout"), [ShaderModule](enum.ShaderModule.html "enum wgpu_hal::vulkan::ShaderModule"), [PipelineCache](struct.PipelineCache.html "struct wgpu_hal::vulkan::PipelineCache")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[RenderPipeline](struct.RenderPipeline.html "struct wgpu_hal::vulkan::RenderPipeline"), [PipelineError](../enum.PipelineError.html "enum wgpu_hal::PipelineError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2221-2225)§

#### unsafe fn [destroy_render_pipeline](../trait.Device.html#tymethod.destroy_render_pipeline)(&self, pipeline: [RenderPipeline](struct.RenderPipeline.html "struct wgpu_hal::vulkan::RenderPipeline"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2227-2274)§

#### unsafe fn [create_compute_pipeline](../trait.Device.html#tymethod.create_compute_pipeline)( &self, desc: &[ComputePipelineDescriptor](../struct.ComputePipelineDescriptor.html "struct wgpu_hal::ComputePipelineDescriptor")<'_, [PipelineLayout](struct.PipelineLayout.html "struct wgpu_hal::vulkan::PipelineLayout"), [ShaderModule](enum.ShaderModule.html "enum wgpu_hal::vulkan::ShaderModule"), [PipelineCache](struct.PipelineCache.html "struct wgpu_hal::vulkan::PipelineCache")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[ComputePipeline](struct.ComputePipeline.html "struct wgpu_hal::vulkan::ComputePipeline"), [PipelineError](../enum.PipelineError.html "enum wgpu_hal::PipelineError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2276-2280)§

#### unsafe fn [destroy_compute_pipeline](../trait.Device.html#tymethod.destroy_compute_pipeline)(&self, pipeline: [ComputePipeline](struct.ComputePipeline.html "struct wgpu_hal::vulkan::ComputePipeline"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2282-2418)§

#### unsafe fn [create_ray_tracing_pipeline](../trait.Device.html#tymethod.create_ray_tracing_pipeline)( &self, desc: &[RayTracingPipelineDescriptor](../struct.RayTracingPipelineDescriptor.html "struct wgpu_hal::RayTracingPipelineDescriptor")<'_, [PipelineLayout](struct.PipelineLayout.html "struct wgpu_hal::vulkan::PipelineLayout"), [ShaderModule](enum.ShaderModule.html "enum wgpu_hal::vulkan::ShaderModule"), [PipelineCache](struct.PipelineCache.html "struct wgpu_hal::vulkan::PipelineCache")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[RayTracingPipeline](struct.RayTracingPipeline.html "struct wgpu_hal::vulkan::RayTracingPipeline"), [PipelineError](../enum.PipelineError.html "enum wgpu_hal::PipelineError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2420-2424)§

#### unsafe fn [destroy_ray_tracing_pipeline](../trait.Device.html#tymethod.destroy_ray_tracing_pipeline)(&self, pipeline: [RayTracingPipeline](struct.RayTracingPipeline.html "struct wgpu_hal::vulkan::RayTracingPipeline"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2426-2452)§

#### unsafe fn [get_raytracing_pipeline_group_data](../trait.Device.html#tymethod.get_raytracing_pipeline_group_data)( &self, pipeline: &[RayTracingPipeline](struct.RayTracingPipeline.html "struct wgpu_hal::vulkan::RayTracingPipeline"), groups: [Range](https://doc.rust-lang.org/nightly/core/ops/range/struct.Range.html "struct core::ops::range::Range")<[u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html)>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html)>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

Obtain the opaque data from each group, behaves as if group 0 is the ray generation, group 1 is the miss shader, and group 2.. are the intersection groups.

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2454-2467)§

#### unsafe fn [create_pipeline_cache](../trait.Device.html#tymethod.create_pipeline_cache)( &self, desc: &[PipelineCacheDescriptor](../struct.PipelineCacheDescriptor.html "struct wgpu_hal::PipelineCacheDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[PipelineCache](struct.PipelineCache.html "struct wgpu_hal::vulkan::PipelineCache"), [PipelineCacheError](../enum.PipelineCacheError.html "enum wgpu_hal::PipelineCacheError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2468-2470)§

#### fn [pipeline_cache_validation_key](../trait.Device.html#method.pipeline_cache_validation_key)(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html); [16](https://doc.rust-lang.org/nightly/std/primitive.array.html)]>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2471-2473)§

#### unsafe fn [destroy_pipeline_cache](../trait.Device.html#tymethod.destroy_pipeline_cache)(&self, cache: [PipelineCache](struct.PipelineCache.html "struct wgpu_hal::vulkan::PipelineCache"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2474-2520)§

#### unsafe fn [create_query_set](../trait.Device.html#tymethod.create_query_set)( &self, desc: &[QuerySetDescriptor](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/struct.QuerySetDescriptor.html "struct wgpu_types::QuerySetDescriptor")<[Label](../type.Label.html "type wgpu_hal::Label")<'_>>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[QuerySet](struct.QuerySet.html "struct wgpu_hal::vulkan::QuerySet"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2522-2526)§

#### unsafe fn [destroy_query_set](../trait.Device.html#tymethod.destroy_query_set)(&self, set: [QuerySet](struct.QuerySet.html "struct wgpu_hal::vulkan::QuerySet"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2528-2546)§

#### unsafe fn [create_fence](../trait.Device.html#tymethod.create_fence)(&self) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Fence](enum.Fence.html "enum wgpu_hal::vulkan::Fence"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2547-2571)§

#### unsafe fn [destroy_fence](../trait.Device.html#tymethod.destroy_fence)(&self, fence: [Fence](enum.Fence.html "enum wgpu_hal::vulkan::Fence"))

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2572-2580)§

#### unsafe fn [get_fence_value](../trait.Device.html#tymethod.get_fence_value)( &self, fence: &[Fence](enum.Fence.html "enum wgpu_hal::vulkan::Fence"), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[FenceValue](../type.FenceValue.html "type wgpu_hal::FenceValue"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2581-2592)§

#### unsafe fn [wait](../trait.Device.html#tymethod.wait)( &self, fence: &[Fence](enum.Fence.html "enum wgpu_hal::vulkan::Fence"), wait_value: [FenceValue](../type.FenceValue.html "type wgpu_hal::FenceValue"), timeout: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[Duration](https://doc.rust-lang.org/nightly/core/time/struct.Duration.html "struct core::time::Duration")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

Wait for `fence` to reach `value`. [Read more](../trait.Device.html#tymethod.wait)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2594-2608)§

#### unsafe fn [start_graphics_debugger_capture](../trait.Device.html#tymethod.start_graphics_debugger_capture)(&self) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Start a graphics debugger capture. [Read more](../trait.Device.html#tymethod.start_graphics_debugger_capture)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2609-2622)§

#### unsafe fn [stop_graphics_debugger_capture](../trait.Device.html#tymethod.stop_graphics_debugger_capture)(&self)

Stop a graphics debugger capture. [Read more](../trait.Device.html#tymethod.stop_graphics_debugger_capture)

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2624-2627)§

#### unsafe fn [pipeline_cache_get_data](../trait.Device.html#method.pipeline_cache_get_data)( &self, cache: &[PipelineCache](struct.PipelineCache.html "struct wgpu_hal::vulkan::PipelineCache"), ) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html)>>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2629-2777)§

#### unsafe fn [get_acceleration_structure_build_sizes](../trait.Device.html#tymethod.get_acceleration_structure_build_sizes)<'a>( &self, desc: &[GetAccelerationStructureBuildSizesDescriptor](../struct.GetAccelerationStructureBuildSizesDescriptor.html "struct wgpu_hal::GetAccelerationStructureBuildSizesDescriptor")<'a, [Buffer](struct.Buffer.html "struct wgpu_hal::vulkan::Buffer")>, ) -> [AccelerationStructureBuildSizes](../struct.AccelerationStructureBuildSizes.html "struct wgpu_hal::AccelerationStructureBuildSizes")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2779-2798)§

#### unsafe fn [get_acceleration_structure_device_address](../trait.Device.html#tymethod.get_acceleration_structure_device_address)( &self, acceleration_structure: &[AccelerationStructure](struct.AccelerationStructure.html "struct wgpu_hal::vulkan::AccelerationStructure"), ) -> [BufferAddress](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/type.BufferAddress.html "type wgpu_types::BufferAddress")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2800-2913)§

#### unsafe fn [create_acceleration_structure](../trait.Device.html#tymethod.create_acceleration_structure)( &self, desc: &[AccelerationStructureDescriptor](../struct.AccelerationStructureDescriptor.html "struct wgpu_hal::AccelerationStructureDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[AccelerationStructure](struct.AccelerationStructure.html "struct wgpu_hal::vulkan::AccelerationStructure"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2915-2944)§

#### unsafe fn [destroy_acceleration_structure](../trait.Device.html#tymethod.destroy_acceleration_structure)( &self, acceleration_structure: [AccelerationStructure](struct.AccelerationStructure.html "struct wgpu_hal::vulkan::AccelerationStructure"), )

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2946-2952)§

#### fn [get_internal_counters](../trait.Device.html#tymethod.get_internal_counters)(&self) -> [HalCounters](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/counters/struct.HalCounters.html "struct wgpu_types::counters::HalCounters")

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2954-2985)§

#### fn [generate_allocator_report](../trait.Device.html#method.generate_allocator_report)(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[AllocatorReport](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/counters/struct.AllocatorReport.html "struct wgpu_types::counters::AllocatorReport")>

[Source](../../src/wgpu_hal/vulkan/device.rs.html#2987-2999)§

#### fn [tlas_instance_to_bytes](../trait.Device.html#tymethod.tlas_instance_to_bytes)(&self, instance: [TlasInstance](../struct.TlasInstance.html "struct wgpu_hal::TlasInstance")) -> [Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html)> ⓘ

[Source](../../src/wgpu_hal/vulkan/device.rs.html#3001-3025)§

#### fn [check_if_oom](../trait.Device.html#tymethod.check_if_oom)(&self) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[()](https://doc.rust-lang.org/nightly/std/primitive.unit.html), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#571-573)§

### impl [Drop](https://doc.rust-lang.org/nightly/core/ops/drop/trait.Drop.html "trait core::ops::drop::Drop") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#572)§

#### fn [drop](https://doc.rust-lang.org/nightly/core/ops/drop/trait.Drop.html#method.drop)(&mut self)

Executes the destructor for this type. [Read more](https://doc.rust-lang.org/nightly/core/ops/drop/trait.Drop.html#method.drop)

[Source](https://doc.rust-lang.org/nightly/src/core/ops/drop.rs.html#267)§

#### fn [pin_drop](https://doc.rust-lang.org/nightly/core/ops/drop/trait.Drop.html#method.pin_drop)(self: [Pin](https://doc.rust-lang.org/nightly/core/pin/struct.Pin.html "struct core::pin::Pin")<&mut Self>)

🔬This is a nightly-only experimental API. (`pin_ergonomics`)

Execute the destructor for this type, but different to [`Drop::drop`](https://doc.rust-lang.org/nightly/core/ops/drop/trait.Drop.html#method.drop "method core::ops::drop::Drop::drop"), it requires `self` to be pinned. [Read more](https://doc.rust-lang.org/nightly/core/ops/drop/trait.Drop.html#method.pin_drop)

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

### impl [DynResource](../trait.DynResource.html "trait wgpu_hal::DynResource") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

#### fn [as_any](../trait.DynResource.html#tymethod.as_any)(&self) -> &dyn [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

#### fn [as_any_mut](../trait.DynResource.html#tymethod.as_any_mut)(&mut self) -> &mut dyn [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any")

## Auto Trait Implementations§

§

### impl ![Freeze](https://doc.rust-lang.org/nightly/core/marker/trait.Freeze.html "trait core::marker::Freeze") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

§

### impl ![RefUnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.RefUnwindSafe.html "trait core::panic::unwind_safe::RefUnwindSafe") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

§

### impl ![UnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.UnwindSafe.html "trait core::panic::unwind_safe::UnwindSafe") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

§

### impl [Send](https://doc.rust-lang.org/nightly/core/marker/trait.Send.html "trait core::marker::Send") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

§

### impl [Sync](https://doc.rust-lang.org/nightly/core/marker/trait.Sync.html "trait core::marker::Sync") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

§

### impl [Unpin](https://doc.rust-lang.org/nightly/core/marker/trait.Unpin.html "trait core::marker::Unpin") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

§

### impl [UnsafeUnpin](https://doc.rust-lang.org/nightly/core/marker/trait.UnsafeUnpin.html "trait core::marker::UnsafeUnpin") for [Device](struct.Device.html "struct wgpu_hal::vulkan::Device")

## Blanket Implementations§

[Source](https://doc.rust-lang.org/nightly/src/core/any.rs.html#142)§

### impl<T> [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any") for T

where T: 'static + ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://doc.rust-lang.org/nightly/src/core/any.rs.html#143)§

#### fn [type_id](https://doc.rust-lang.org/nightly/core/any/trait.Any.html#tymethod.type_id)(&self) -> [TypeId](https://doc.rust-lang.org/nightly/core/any/struct.TypeId.html "struct core::any::TypeId")

Gets the `TypeId` of `self`. [Read more](https://doc.rust-lang.org/nightly/core/any/trait.Any.html#tymethod.type_id)

[Source](https://doc.rust-lang.org/nightly/src/core/borrow.rs.html#212)§

### impl<T> [Borrow](https://doc.rust-lang.org/nightly/core/borrow/trait.Borrow.html "trait core::borrow::Borrow")<T> for T

where T: ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://doc.rust-lang.org/nightly/src/core/borrow.rs.html#214)§

#### fn [borrow](https://doc.rust-lang.org/nightly/core/borrow/trait.Borrow.html#tymethod.borrow)(&self) -> [&T](https://doc.rust-lang.org/nightly/std/primitive.reference.html)

Immutably borrows from an owned value. [Read more](https://doc.rust-lang.org/nightly/core/borrow/trait.Borrow.html#tymethod.borrow)

[Source](https://doc.rust-lang.org/nightly/src/core/borrow.rs.html#221)§

### impl<T> [BorrowMut](https://doc.rust-lang.org/nightly/core/borrow/trait.BorrowMut.html "trait core::borrow::BorrowMut")<T> for T

where T: ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://doc.rust-lang.org/nightly/src/core/borrow.rs.html#222)§

#### fn [borrow_mut](https://doc.rust-lang.org/nightly/core/borrow/trait.BorrowMut.html#tymethod.borrow_mut)(&mut self) -> [&mut T](https://doc.rust-lang.org/nightly/std/primitive.reference.html)

Mutably borrows from an owned value. [Read more](https://doc.rust-lang.org/nightly/core/borrow/trait.BorrowMut.html#tymethod.borrow_mut)

[Source](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/src/zerocopy/pointer/invariant.rs.html#246)§

### impl<ST, DT> [CastableFrom](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/trait.CastableFrom.html "trait zerocopy::pointer::invariant::CastableFrom")<ST, [Initialized](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/enum.Initialized.html "enum zerocopy::pointer::invariant::Initialized"), [Initialized](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/enum.Initialized.html "enum zerocopy::pointer::invariant::Initialized")> for DT

where ST: ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"), DT: ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/src/zerocopy/pointer/invariant.rs.html#244)§

### impl<ST, DT> [CastableFrom](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/trait.CastableFrom.html "trait zerocopy::pointer::invariant::CastableFrom")<ST, [Uninit](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/enum.Uninit.html "enum zerocopy::pointer::invariant::Uninit"), [Uninit](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/enum.Uninit.html "enum zerocopy::pointer::invariant::Uninit")> for DT

where ST: ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"), DT: ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/src/khronos_egl/lib.rs.html#148)§

### impl<T> [Downcast](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/khronos_egl/trait.Downcast.html "trait khronos_egl::Downcast")<T> for T

[Source](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/src/khronos_egl/lib.rs.html#149)§

#### fn [downcast](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/khronos_egl/trait.Downcast.html#tymethod.downcast)(&self) -> [&T](https://doc.rust-lang.org/nightly/std/primitive.reference.html)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#185-622)§

### impl<D> [DynDevice](../trait.DynDevice.html "trait wgpu_hal::DynDevice") for D

where D: [Device](../trait.Device.html "trait wgpu_hal::Device") \+ [DynResource](../trait.DynResource.html "trait wgpu_hal::DynResource"),

[Source](../../src/wgpu_hal/dynamic/device.rs.html#186-191)§

#### unsafe fn [create_buffer](../trait.DynDevice.html#tymethod.create_buffer)( &self, desc: &[BufferDescriptor](../struct.BufferDescriptor.html "struct wgpu_hal::BufferDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#193-195)§

#### unsafe fn [destroy_buffer](../trait.DynDevice.html#tymethod.destroy_buffer)(&self, buffer: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#196-199)§

#### unsafe fn [add_raw_buffer](../trait.DynDevice.html#tymethod.add_raw_buffer)(&self, buffer: &(dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer") \+ 'static))

[Source](../../src/wgpu_hal/dynamic/device.rs.html#201-208)§

#### unsafe fn [map_buffer](../trait.DynDevice.html#tymethod.map_buffer)( &self, buffer: &(dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer") \+ 'static), range: [Range](https://doc.rust-lang.org/nightly/core/ops/range/struct.Range.html "struct core::ops::range::Range")<[u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html)>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[BufferMapping](../struct.BufferMapping.html "struct wgpu_hal::BufferMapping"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#210-213)§

#### unsafe fn [unmap_buffer](../trait.DynDevice.html#tymethod.unmap_buffer)(&self, buffer: &(dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer") \+ 'static))

[Source](../../src/wgpu_hal/dynamic/device.rs.html#215-218)§

#### unsafe fn [flush_mapped_ranges](../trait.DynDevice.html#tymethod.flush_mapped_ranges)( &self, buffer: &(dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer") \+ 'static), ranges: &[[Range](https://doc.rust-lang.org/nightly/core/ops/range/struct.Range.html "struct core::ops::range::Range")<[u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html)>], )

[Source](../../src/wgpu_hal/dynamic/device.rs.html#220-223)§

#### unsafe fn [invalidate_mapped_ranges](../trait.DynDevice.html#tymethod.invalidate_mapped_ranges)( &self, buffer: &(dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer") \+ 'static), ranges: &[[Range](https://doc.rust-lang.org/nightly/core/ops/range/struct.Range.html "struct core::ops::range::Range")<[u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html)>], )

[Source](../../src/wgpu_hal/dynamic/device.rs.html#225-234)§

#### unsafe fn [create_texture](../trait.DynDevice.html#tymethod.create_texture)( &self, desc: &[TextureDescriptor](../struct.TextureDescriptor.html "struct wgpu_hal::TextureDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynTexture](../trait.DynTexture.html "trait wgpu_hal::DynTexture")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#236-238)§

#### unsafe fn [destroy_texture](../trait.DynDevice.html#tymethod.destroy_texture)(&self, texture: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynTexture](../trait.DynTexture.html "trait wgpu_hal::DynTexture")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#240-243)§

#### unsafe fn [add_raw_texture](../trait.DynDevice.html#tymethod.add_raw_texture)(&self, texture: &(dyn [DynTexture](../trait.DynTexture.html "trait wgpu_hal::DynTexture") \+ 'static))

[Source](../../src/wgpu_hal/dynamic/device.rs.html#245-256)§

#### unsafe fn [create_texture_view](../trait.DynDevice.html#tymethod.create_texture_view)( &self, texture: &(dyn [DynTexture](../trait.DynTexture.html "trait wgpu_hal::DynTexture") \+ 'static), desc: &[TextureViewDescriptor](../struct.TextureViewDescriptor.html "struct wgpu_hal::TextureViewDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynTextureView](../trait.DynTextureView.html "trait wgpu_hal::DynTextureView")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#258-260)§

#### unsafe fn [destroy_texture_view](../trait.DynDevice.html#tymethod.destroy_texture_view)(&self, view: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynTextureView](../trait.DynTextureView.html "trait wgpu_hal::DynTextureView")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#262-271)§

#### unsafe fn [create_sampler](../trait.DynDevice.html#tymethod.create_sampler)( &self, desc: &[SamplerDescriptor](../struct.SamplerDescriptor.html "struct wgpu_hal::SamplerDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynSampler](../trait.DynSampler.html "trait wgpu_hal::DynSampler")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#273-275)§

#### unsafe fn [destroy_sampler](../trait.DynDevice.html#tymethod.destroy_sampler)(&self, sampler: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynSampler](../trait.DynSampler.html "trait wgpu_hal::DynSampler")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#277-287)§

#### unsafe fn [create_command_encoder](../trait.DynDevice.html#tymethod.create_command_encoder)( &self, desc: &[CommandEncoderDescriptor](../struct.CommandEncoderDescriptor.html "struct wgpu_hal::CommandEncoderDescriptor")<'_, dyn [DynQueue](../trait.DynQueue.html "trait wgpu_hal::DynQueue")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynCommandEncoder](../trait.DynCommandEncoder.html "trait wgpu_hal::DynCommandEncoder")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#289-295)§

#### unsafe fn [create_bind_group_layout](../trait.DynDevice.html#tymethod.create_bind_group_layout)( &self, desc: &[BindGroupLayoutDescriptor](../struct.BindGroupLayoutDescriptor.html "struct wgpu_hal::BindGroupLayoutDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynBindGroupLayout](../trait.DynBindGroupLayout.html "trait wgpu_hal::DynBindGroupLayout")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#297-299)§

#### unsafe fn [destroy_bind_group_layout](../trait.DynDevice.html#tymethod.destroy_bind_group_layout)( &self, bg_layout: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynBindGroupLayout](../trait.DynBindGroupLayout.html "trait wgpu_hal::DynBindGroupLayout")>, )

[Source](../../src/wgpu_hal/dynamic/device.rs.html#301-319)§

#### unsafe fn [create_pipeline_layout](../trait.DynDevice.html#tymethod.create_pipeline_layout)( &self, desc: &[PipelineLayoutDescriptor](../struct.PipelineLayoutDescriptor.html "struct wgpu_hal::PipelineLayoutDescriptor")<'_, dyn [DynBindGroupLayout](../trait.DynBindGroupLayout.html "trait wgpu_hal::DynBindGroupLayout")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynPipelineLayout](../trait.DynPipelineLayout.html "trait wgpu_hal::DynPipelineLayout")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#321-323)§

#### unsafe fn [destroy_pipeline_layout](../trait.DynDevice.html#tymethod.destroy_pipeline_layout)( &self, pipeline_layout: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynPipelineLayout](../trait.DynPipelineLayout.html "trait wgpu_hal::DynPipelineLayout")>, )

[Source](../../src/wgpu_hal/dynamic/device.rs.html#325-374)§

#### unsafe fn [create_bind_group](../trait.DynDevice.html#tymethod.create_bind_group)( &self, desc: &[BindGroupDescriptor](../struct.BindGroupDescriptor.html "struct wgpu_hal::BindGroupDescriptor")<'_, dyn [DynBindGroupLayout](../trait.DynBindGroupLayout.html "trait wgpu_hal::DynBindGroupLayout"), dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer"), dyn [DynSampler](../trait.DynSampler.html "trait wgpu_hal::DynSampler"), dyn [DynTextureView](../trait.DynTextureView.html "trait wgpu_hal::DynTextureView"), dyn [DynAccelerationStructure](../trait.DynAccelerationStructure.html "trait wgpu_hal::DynAccelerationStructure")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynBindGroup](../trait.DynBindGroup.html "trait wgpu_hal::DynBindGroup")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#376-378)§

#### unsafe fn [destroy_bind_group](../trait.DynDevice.html#tymethod.destroy_bind_group)(&self, group: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynBindGroup](../trait.DynBindGroup.html "trait wgpu_hal::DynBindGroup")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#380-387)§

#### unsafe fn [create_shader_module](../trait.DynDevice.html#tymethod.create_shader_module)( &self, desc: &[ShaderModuleDescriptor](../struct.ShaderModuleDescriptor.html "struct wgpu_hal::ShaderModuleDescriptor")<'_>, shader: [ShaderInput](../enum.ShaderInput.html "enum wgpu_hal::ShaderInput")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynShaderModule](../trait.DynShaderModule.html "trait wgpu_hal::DynShaderModule")>, [ShaderError](../enum.ShaderError.html "enum wgpu_hal::ShaderError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#389-391)§

#### unsafe fn [destroy_shader_module](../trait.DynDevice.html#tymethod.destroy_shader_module)(&self, module: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynShaderModule](../trait.DynShaderModule.html "trait wgpu_hal::DynShaderModule")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#393-431)§

#### unsafe fn [create_render_pipeline](../trait.DynDevice.html#tymethod.create_render_pipeline)( &self, desc: &[RenderPipelineDescriptor](../struct.RenderPipelineDescriptor.html "struct wgpu_hal::RenderPipelineDescriptor")<'_, dyn [DynPipelineLayout](../trait.DynPipelineLayout.html "trait wgpu_hal::DynPipelineLayout"), dyn [DynShaderModule](../trait.DynShaderModule.html "trait wgpu_hal::DynShaderModule"), dyn [DynPipelineCache](../trait.DynPipelineCache.html "trait wgpu_hal::DynPipelineCache")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynRenderPipeline](../trait.DynRenderPipeline.html "trait wgpu_hal::DynRenderPipeline")>, [PipelineError](../enum.PipelineError.html "enum wgpu_hal::PipelineError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#433-435)§

#### unsafe fn [destroy_render_pipeline](../trait.DynDevice.html#tymethod.destroy_render_pipeline)(&self, pipeline: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynRenderPipeline](../trait.DynRenderPipeline.html "trait wgpu_hal::DynRenderPipeline")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#437-454)§

#### unsafe fn [create_compute_pipeline](../trait.DynDevice.html#tymethod.create_compute_pipeline)( &self, desc: &[ComputePipelineDescriptor](../struct.ComputePipelineDescriptor.html "struct wgpu_hal::ComputePipelineDescriptor")<'_, dyn [DynPipelineLayout](../trait.DynPipelineLayout.html "trait wgpu_hal::DynPipelineLayout"), dyn [DynShaderModule](../trait.DynShaderModule.html "trait wgpu_hal::DynShaderModule"), dyn [DynPipelineCache](../trait.DynPipelineCache.html "trait wgpu_hal::DynPipelineCache")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynComputePipeline](../trait.DynComputePipeline.html "trait wgpu_hal::DynComputePipeline")>, [PipelineError](../enum.PipelineError.html "enum wgpu_hal::PipelineError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#456-458)§

#### unsafe fn [destroy_compute_pipeline](../trait.DynDevice.html#tymethod.destroy_compute_pipeline)(&self, pipeline: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynComputePipeline](../trait.DynComputePipeline.html "trait wgpu_hal::DynComputePipeline")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#460-492)§

#### unsafe fn [create_ray_tracing_pipeline](../trait.DynDevice.html#tymethod.create_ray_tracing_pipeline)( &self, desc: &[RayTracingPipelineDescriptor](../struct.RayTracingPipelineDescriptor.html "struct wgpu_hal::RayTracingPipelineDescriptor")<'_, dyn [DynPipelineLayout](../trait.DynPipelineLayout.html "trait wgpu_hal::DynPipelineLayout"), dyn [DynShaderModule](../trait.DynShaderModule.html "trait wgpu_hal::DynShaderModule"), dyn [DynPipelineCache](../trait.DynPipelineCache.html "trait wgpu_hal::DynPipelineCache")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynRayTracingPipeline](../trait.DynRayTracingPipeline.html "trait wgpu_hal::DynRayTracingPipeline")>, [PipelineError](../enum.PipelineError.html "enum wgpu_hal::PipelineError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#494-498)§

#### unsafe fn [destroy_ray_tracing_pipeline](../trait.DynDevice.html#tymethod.destroy_ray_tracing_pipeline)( &self, pipeline: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynRayTracingPipeline](../trait.DynRayTracingPipeline.html "trait wgpu_hal::DynRayTracingPipeline")>, )

[Source](../../src/wgpu_hal/dynamic/device.rs.html#499-507)§

#### unsafe fn [get_raytracing_pipeline_group_data](../trait.DynDevice.html#tymethod.get_raytracing_pipeline_group_data)( &self, pipeline: &(dyn [DynRayTracingPipeline](../trait.DynRayTracingPipeline.html "trait wgpu_hal::DynRayTracingPipeline") \+ 'static), groups: [Range](https://doc.rust-lang.org/nightly/core/ops/range/struct.Range.html "struct core::ops::range::Range")<[u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html)>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html)>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#509-515)§

#### unsafe fn [create_pipeline_cache](../trait.DynDevice.html#tymethod.create_pipeline_cache)( &self, desc: &[PipelineCacheDescriptor](../struct.PipelineCacheDescriptor.html "struct wgpu_hal::PipelineCacheDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynPipelineCache](../trait.DynPipelineCache.html "trait wgpu_hal::DynPipelineCache")>, [PipelineCacheError](../enum.PipelineCacheError.html "enum wgpu_hal::PipelineCacheError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#517-519)§

#### fn [pipeline_cache_validation_key](../trait.DynDevice.html#method.pipeline_cache_validation_key)(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html); [16](https://doc.rust-lang.org/nightly/std/primitive.array.html)]>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#521-523)§

#### unsafe fn [destroy_pipeline_cache](../trait.DynDevice.html#tymethod.destroy_pipeline_cache)( &self, pipeline_cache: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynPipelineCache](../trait.DynPipelineCache.html "trait wgpu_hal::DynPipelineCache")>, )

[Source](../../src/wgpu_hal/dynamic/device.rs.html#525-530)§

#### unsafe fn [create_query_set](../trait.DynDevice.html#tymethod.create_query_set)( &self, desc: &[QuerySetDescriptor](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/struct.QuerySetDescriptor.html "struct wgpu_types::QuerySetDescriptor")<[Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<&[str](https://doc.rust-lang.org/nightly/std/primitive.str.html)>>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynQuerySet](../trait.DynQuerySet.html "trait wgpu_hal::DynQuerySet")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#532-534)§

#### unsafe fn [destroy_query_set](../trait.DynDevice.html#tymethod.destroy_query_set)(&self, query_set: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynQuerySet](../trait.DynQuerySet.html "trait wgpu_hal::DynQuerySet")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#536-538)§

#### unsafe fn [create_fence](../trait.DynDevice.html#tymethod.create_fence)(&self) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynFence](../trait.DynFence.html "trait wgpu_hal::DynFence")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#540-542)§

#### unsafe fn [destroy_fence](../trait.DynDevice.html#tymethod.destroy_fence)(&self, fence: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynFence](../trait.DynFence.html "trait wgpu_hal::DynFence")>)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#544-547)§

#### unsafe fn [get_fence_value](../trait.DynDevice.html#tymethod.get_fence_value)( &self, fence: &(dyn [DynFence](../trait.DynFence.html "trait wgpu_hal::DynFence") \+ 'static), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#549-557)§

#### unsafe fn [wait](../trait.DynDevice.html#tymethod.wait)( &self, fence: &(dyn [DynFence](../trait.DynFence.html "trait wgpu_hal::DynFence") \+ 'static), value: [u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html), timeout: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[Duration](https://doc.rust-lang.org/nightly/core/time/struct.Duration.html "struct core::time::Duration")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#559-561)§

#### unsafe fn [start_graphics_debugger_capture](../trait.DynDevice.html#tymethod.start_graphics_debugger_capture)(&self) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#563-565)§

#### unsafe fn [stop_graphics_debugger_capture](../trait.DynDevice.html#tymethod.stop_graphics_debugger_capture)(&self)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#567-570)§

#### unsafe fn [pipeline_cache_get_data](../trait.DynDevice.html#tymethod.pipeline_cache_get_data)( &self, cache: &(dyn [DynPipelineCache](../trait.DynPipelineCache.html "trait wgpu_hal::DynPipelineCache") \+ 'static), ) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html)>>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#572-578)§

#### unsafe fn [create_acceleration_structure](../trait.DynDevice.html#tymethod.create_acceleration_structure)( &self, desc: &[AccelerationStructureDescriptor](../struct.AccelerationStructureDescriptor.html "struct wgpu_hal::AccelerationStructureDescriptor")<'_>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynAccelerationStructure](../trait.DynAccelerationStructure.html "trait wgpu_hal::DynAccelerationStructure")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#580-590)§

#### unsafe fn [get_acceleration_structure_build_sizes](../trait.DynDevice.html#tymethod.get_acceleration_structure_build_sizes)( &self, desc: &[GetAccelerationStructureBuildSizesDescriptor](../struct.GetAccelerationStructureBuildSizesDescriptor.html "struct wgpu_hal::GetAccelerationStructureBuildSizesDescriptor")<'_, dyn [DynBuffer](../trait.DynBuffer.html "trait wgpu_hal::DynBuffer")>, ) -> [AccelerationStructureBuildSizes](../struct.AccelerationStructureBuildSizes.html "struct wgpu_hal::AccelerationStructureBuildSizes")

[Source](../../src/wgpu_hal/dynamic/device.rs.html#592-598)§

#### unsafe fn [get_acceleration_structure_device_address](../trait.DynDevice.html#tymethod.get_acceleration_structure_device_address)( &self, acceleration_structure: &(dyn [DynAccelerationStructure](../trait.DynAccelerationStructure.html "trait wgpu_hal::DynAccelerationStructure") \+ 'static), ) -> [u64](https://doc.rust-lang.org/nightly/std/primitive.u64.html)

[Source](../../src/wgpu_hal/dynamic/device.rs.html#600-605)§

#### unsafe fn [destroy_acceleration_structure](../trait.DynDevice.html#tymethod.destroy_acceleration_structure)( &self, acceleration_structure: [Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynAccelerationStructure](../trait.DynAccelerationStructure.html "trait wgpu_hal::DynAccelerationStructure")>, )

[Source](../../src/wgpu_hal/dynamic/device.rs.html#607-609)§

#### fn [tlas_instance_to_bytes](../trait.DynDevice.html#tymethod.tlas_instance_to_bytes)(&self, instance: [TlasInstance](../struct.TlasInstance.html "struct wgpu_hal::TlasInstance")) -> [Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html)> ⓘ

[Source](../../src/wgpu_hal/dynamic/device.rs.html#611-613)§

#### fn [get_internal_counters](../trait.DynDevice.html#tymethod.get_internal_counters)(&self) -> [HalCounters](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/counters/struct.HalCounters.html "struct wgpu_types::counters::HalCounters")

[Source](../../src/wgpu_hal/dynamic/device.rs.html#615-617)§

#### fn [generate_allocator_report](../trait.DynDevice.html#tymethod.generate_allocator_report)(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[AllocatorReport](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/counters/struct.AllocatorReport.html "struct wgpu_types::counters::AllocatorReport")>

[Source](../../src/wgpu_hal/dynamic/device.rs.html#619-621)§

#### fn [check_if_oom](../trait.DynDevice.html#tymethod.check_if_oom)(&self) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[()](https://doc.rust-lang.org/nightly/std/primitive.unit.html), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#787)§

### impl<T> [From](https://doc.rust-lang.org/nightly/core/convert/trait.From.html "trait core::convert::From")<T> for T

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#790)§

#### fn [from](https://doc.rust-lang.org/nightly/core/convert/trait.From.html#tymethod.from)(t: T) -> T

Returns the argument unchanged.

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#769-771)§

### impl<T, U> [Into](https://doc.rust-lang.org/nightly/core/convert/trait.Into.html "trait core::convert::Into")<U> for T

where U: [From](https://doc.rust-lang.org/nightly/core/convert/trait.From.html "trait core::convert::From")<T>,

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#779)§

#### fn [into](https://doc.rust-lang.org/nightly/core/convert/trait.Into.html#tymethod.into)(self) -> U

Calls `U::from(self)`.

That is, this conversion is whatever the implementation of `[From](https://doc.rust-lang.org/nightly/core/convert/trait.From.html "trait core::convert::From")<T> for U` chooses to do.

[Source](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/src/zerocopy/pointer/invariant.rs.html#265)§

### impl<T> [Read](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/trait.Read.html "trait zerocopy::pointer::invariant::Read")<[Exclusive](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/enum.Exclusive.html "enum zerocopy::pointer::invariant::Exclusive"), [BecauseExclusive](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/enum.BecauseExclusive.html "enum zerocopy::pointer::invariant::BecauseExclusive")> for T

where T: ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#814-816)§

### impl<T, U> [TryFrom](https://doc.rust-lang.org/nightly/core/convert/trait.TryFrom.html "trait core::convert::TryFrom")<U> for T

where U: [Into](https://doc.rust-lang.org/nightly/core/convert/trait.Into.html "trait core::convert::Into")<T>,

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#818)§

#### type [Error](https://doc.rust-lang.org/nightly/core/convert/trait.TryFrom.html#associatedtype.Error) = [!](https://doc.rust-lang.org/nightly/std/primitive.never.html)

The type returned in the event of a conversion error.

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#821)§

#### fn [try_from](https://doc.rust-lang.org/nightly/core/convert/trait.TryFrom.html#tymethod.try_from)(value: U) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<T, [!](https://doc.rust-lang.org/nightly/std/primitive.never.html)>

Performs the conversion.

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#798-800)§

### impl<T, U> [TryInto](https://doc.rust-lang.org/nightly/core/convert/trait.TryInto.html "trait core::convert::TryInto")<U> for T

where U: [TryFrom](https://doc.rust-lang.org/nightly/core/convert/trait.TryFrom.html "trait core::convert::TryFrom")<T>,

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#802)§

#### type [Error](https://doc.rust-lang.org/nightly/core/convert/trait.TryInto.html#associatedtype.Error) = <U as [TryFrom](https://doc.rust-lang.org/nightly/core/convert/trait.TryFrom.html "trait core::convert::TryFrom")<T>>::[Error](https://doc.rust-lang.org/nightly/core/convert/trait.TryFrom.html#associatedtype.Error "type core::convert::TryFrom::Error")

The type returned in the event of a conversion error.

[Source](https://doc.rust-lang.org/nightly/src/core/convert/mod.rs.html#805)§

#### fn [try_into](https://doc.rust-lang.org/nightly/core/convert/trait.TryInto.html#tymethod.try_into)(self) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<U, <U as [TryFrom](https://doc.rust-lang.org/nightly/core/convert/trait.TryFrom.html "trait core::convert::TryFrom")<T>>::[Error](https://doc.rust-lang.org/nightly/core/convert/trait.TryFrom.html#associatedtype.Error "type core::convert::TryFrom::Error")>

Performs the conversion.

[Source](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/src/khronos_egl/lib.rs.html#158)§

### impl<T> [Upcast](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/khronos_egl/trait.Upcast.html "trait khronos_egl::Upcast")<T> for T

[Source](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/src/khronos_egl/lib.rs.html#159)§

#### fn [upcast](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/khronos_egl/trait.Upcast.html#tymethod.upcast)(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[&T](https://doc.rust-lang.org/nightly/std/primitive.reference.html)>

[Source](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/src/wgpu_types/send_sync.rs.html#18)§

### impl<T> [WasmNotSend](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/send_sync/trait.WasmNotSend.html "trait wgpu_types::send_sync::WasmNotSend") for T

where T: [Send](https://doc.rust-lang.org/nightly/core/marker/trait.Send.html "trait core::marker::Send"),

[Source](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/src/wgpu_types/send_sync.rs.html#2)§

### impl<T> [WasmNotSendSync](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/send_sync/trait.WasmNotSendSync.html "trait wgpu_types::send_sync::WasmNotSendSync") for T

where T: [WasmNotSend](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/send_sync/trait.WasmNotSend.html "trait wgpu_types::send_sync::WasmNotSend") \+ [WasmNotSync](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/send_sync/trait.WasmNotSync.html "trait wgpu_types::send_sync::WasmNotSync"),

[Source](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/src/wgpu_types/send_sync.rs.html#51)§

### impl<T> [WasmNotSync](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/send_sync/trait.WasmNotSync.html "trait wgpu_types::send_sync::WasmNotSync") for T

where T: [Sync](https://doc.rust-lang.org/nightly/core/marker/trait.Sync.html "trait core::marker::Sync"),
