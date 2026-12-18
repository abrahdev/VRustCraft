<!-- Fuente: https://docs.rs/wgpu/30.0.1/wgpu/struct.Device.html
     Descargado: 2026-12-18. HTML convertido a Markdown (solo documentación). -->

[wgpu](index.html)

# Struct Device Copy item path

[Source](../src/wgpu/api/device.rs.html#20-22)

    pub struct Device { /* private fields */ }

Expand description

Open connection to a graphics and/or compute device.

Responsible for the creation of most rendering and compute resources. These are then used in commands, which are submitted to a [`Queue`](struct.Queue.html "struct wgpu::Queue").

A device may be requested from an adapter with [`Adapter::request_device`](struct.Adapter.html#method.request_device "method wgpu::Adapter::request_device").

Corresponds to [WebGPU `GPUDevice`](https://gpuweb.github.io/gpuweb/#gpu-device).

## Implementations§

[Source](../src/wgpu/api/device.rs.html#37-733)§

### impl [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/api/device.rs.html#40-42)

#### pub fn as_custom<T: [DeviceInterface](custom/trait.DeviceInterface.html "trait wgpu::custom::DeviceInterface")>(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[&T](https://doc.rust-lang.org/nightly/std/primitive.reference.html)>

Available on **`custom`** only.

Returns custom implementation of Device (if custom backend and is internally T)

[Source](../src/wgpu/api/device.rs.html#46-50)

#### pub fn from_custom<T: [DeviceInterface](custom/trait.DeviceInterface.html "trait wgpu::custom::DeviceInterface")>(device: T) -> Self

Available on **`custom`** only.

Creates Device from custom implementation

[Source](../src/wgpu/api/device.rs.html#57-84)

#### pub fn noop(desc: &[DeviceDescriptor](type.DeviceDescriptor.html "type wgpu::DeviceDescriptor")<'_>) -> ([Device](struct.Device.html "struct wgpu::Device"), [Queue](struct.Queue.html "struct wgpu::Queue"))

Available on **crate feature`noop`** only.

Constructs a stub device for testing using [`Backend::Noop`](enum.Backend.html#variant.Noop "variant wgpu::Backend::Noop").

This is a convenience function which avoids the configuration, `async`, and fallibility aspects of constructing a device through `Instance`.

[Source](../src/wgpu/api/device.rs.html#95-97)

#### pub fn poll(&self, poll_type: [PollType](type.PollType.html "type wgpu::PollType")) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[PollStatus](enum.PollStatus.html "enum wgpu::PollStatus"), [PollError](enum.PollError.html "enum wgpu::PollError")>

Check for resource cleanups and mapping callbacks. Will block if [`PollType::Wait`](type.PollType.html#variant.Wait "variant wgpu::PollType::Wait") is passed.

Return `true` if the queue is empty, or `false` if there are more queue submissions still in flight. (Note that, unless access to the [`Queue`](struct.Queue.html "struct wgpu::Queue") is coordinated somehow, this information could be out of date by the time the caller receives it. `Queue`s can be shared between threads, so other threads could submit new work at any time.)

When running on WebGPU, this is a no-op. `Device`s are automatically polled.

[Source](../src/wgpu/api/device.rs.html#105-107)

#### pub fn features(&self) -> [Features](struct.Features.html "struct wgpu::Features")

The [features](struct.Features.html "struct wgpu::Features") which can be used on this device.

This will be equal to the [`required_features`](type.DeviceDescriptor.html#structfield.required_features "field wgpu::DeviceDescriptor::required_features") specified when creating the device. No additional features can be used, even if the underlying adapter can support them.

[Source](../src/wgpu/api/device.rs.html#115-117)

#### pub fn limits(&self) -> [Limits](struct.Limits.html "struct wgpu::Limits")

The limits which can be used on this device.

This will be equal to the [`required_limits`](type.DeviceDescriptor.html#structfield.required_limits "field wgpu::DeviceDescriptor::required_limits") specified when creating the device. No better limits can be used, even if the underlying adapter can support them.

[Source](../src/wgpu/api/device.rs.html#120-122)

#### pub fn adapter_info(&self) -> [AdapterInfo](struct.AdapterInfo.html "struct wgpu::AdapterInfo")

Get info about the adapter that this device was created from.

[Source](../src/wgpu/api/device.rs.html#139-144)

#### pub fn create_shader_module( &self, desc: [ShaderModuleDescriptor](struct.ShaderModuleDescriptor.html "struct wgpu::ShaderModuleDescriptor")<'_>, ) -> [ShaderModule](struct.ShaderModule.html "struct wgpu::ShaderModule")

Creates a shader module.

This function may consume a lot of stack space. Compiler-enforced limits for parsing recursion exist; if shader compilation runs into them, it will return an error gracefully. However, on some build profiles and platforms, the default stack size for a thread may be exceeded before this limit is reached during parsing. Callers should ensure that there is enough stack space for this, particularly if calls to this method are exposed to user input.

[Source](../src/wgpu/api/device.rs.html#158-163)

#### pub unsafe fn create_shader_module_unchecked( &self, desc: [ShaderModuleDescriptor](struct.ShaderModuleDescriptor.html "struct wgpu::ShaderModuleDescriptor")<'_>, ) -> [ShaderModule](struct.ShaderModule.html "struct wgpu::ShaderModule")

👎Deprecated since 24.0.0: 

Use `Device::create_shader_module_trusted(desc, wgpu::ShaderRuntimeChecks::unchecked())` instead.

Deprecated: Use [`create_shader_module_trusted`](struct.Device.html#method.create_shader_module_trusted "method wgpu::Device::create_shader_module_trusted") instead.

##### §Safety

See [`create_shader_module_trusted`](struct.Device.html#method.create_shader_module_trusted "method wgpu::Device::create_shader_module_trusted").

[Source](../src/wgpu/api/device.rs.html#181-188)

#### pub unsafe fn create_shader_module_trusted( &self, desc: [ShaderModuleDescriptor](struct.ShaderModuleDescriptor.html "struct wgpu::ShaderModuleDescriptor")<'_>, runtime_checks: [ShaderRuntimeChecks](struct.ShaderRuntimeChecks.html "struct wgpu::ShaderRuntimeChecks"), ) -> [ShaderModule](struct.ShaderModule.html "struct wgpu::ShaderModule")

Creates a shader module with flags to dictate runtime checks.

When running on WebGPU, this will merely call [`create_shader_module`](struct.Device.html#method.create_shader_module "method wgpu::Device::create_shader_module").

##### §Safety

In contrast with [`create_shader_module`](struct.Device.html#method.create_shader_module "method wgpu::Device::create_shader_module") this function creates a shader module with user-customizable runtime checks which allows shaders to perform operations which can lead to undefined behavior like indexing out of bounds, thus it’s the caller responsibility to pass a shader which doesn’t perform any of this operations.

See the documentation for [`ShaderRuntimeChecks`](struct.ShaderRuntimeChecks.html "struct wgpu::ShaderRuntimeChecks") for more information about specific checks.

[Source](../src/wgpu/api/device.rs.html#197-203)

#### pub unsafe fn create_shader_module_passthrough( &self, desc: [ShaderModuleDescriptorPassthrough](type.ShaderModuleDescriptorPassthrough.html "type wgpu::ShaderModuleDescriptorPassthrough")<'_>, ) -> [ShaderModule](struct.ShaderModule.html "struct wgpu::ShaderModule")

Creates a shader module which will bypass wgpu’s shader tooling and validation and be used directly by the backend.

##### §Safety

This function passes data to the backend as-is and can potentially result in a driver crash or bogus behaviour. No attempt is made to ensure that data is valid.

[Source](../src/wgpu/api/device.rs.html#207-215)

#### pub fn create_command_encoder( &self, desc: &[CommandEncoderDescriptor](type.CommandEncoderDescriptor.html "type wgpu::CommandEncoderDescriptor")<'_>, ) -> [CommandEncoder](struct.CommandEncoder.html "struct wgpu::CommandEncoder")

Creates an empty [`CommandEncoder`](struct.CommandEncoder.html "struct wgpu::CommandEncoder").

[Source](../src/wgpu/api/device.rs.html#219-228)

#### pub fn create_render_bundle_encoder<'a>( &self, desc: &[RenderBundleEncoderDescriptor](struct.RenderBundleEncoderDescriptor.html "struct wgpu::RenderBundleEncoderDescriptor")<'_>, ) -> [RenderBundleEncoder](struct.RenderBundleEncoder.html "struct wgpu::RenderBundleEncoder")<'a>

Creates an empty [`RenderBundleEncoder`](struct.RenderBundleEncoder.html "struct wgpu::RenderBundleEncoder").

[Source](../src/wgpu/api/device.rs.html#232-235)

#### pub fn create_bind_group(&self, desc: &[BindGroupDescriptor](struct.BindGroupDescriptor.html "struct wgpu::BindGroupDescriptor")<'_>) -> [BindGroup](struct.BindGroup.html "struct wgpu::BindGroup")

Creates a new [`BindGroup`](struct.BindGroup.html "struct wgpu::BindGroup").

[Source](../src/wgpu/api/device.rs.html#239-245)

#### pub fn create_bind_group_layout( &self, desc: &[BindGroupLayoutDescriptor](struct.BindGroupLayoutDescriptor.html "struct wgpu::BindGroupLayoutDescriptor")<'_>, ) -> [BindGroupLayout](struct.BindGroupLayout.html "struct wgpu::BindGroupLayout")

Creates a [`BindGroupLayout`](struct.BindGroupLayout.html "struct wgpu::BindGroupLayout").

[Source](../src/wgpu/api/device.rs.html#249-252)

#### pub fn create_pipeline_layout( &self, desc: &[PipelineLayoutDescriptor](struct.PipelineLayoutDescriptor.html "struct wgpu::PipelineLayoutDescriptor")<'_>, ) -> [PipelineLayout](struct.PipelineLayout.html "struct wgpu::PipelineLayout")

Creates a [`PipelineLayout`](struct.PipelineLayout.html "struct wgpu::PipelineLayout").

[Source](../src/wgpu/api/device.rs.html#256-259)

#### pub fn create_render_pipeline( &self, desc: &[RenderPipelineDescriptor](struct.RenderPipelineDescriptor.html "struct wgpu::RenderPipelineDescriptor")<'_>, ) -> [RenderPipeline](struct.RenderPipeline.html "struct wgpu::RenderPipeline")

Creates a [`RenderPipeline`](struct.RenderPipeline.html "struct wgpu::RenderPipeline").

[Source](../src/wgpu/api/device.rs.html#263-266)

#### pub fn create_mesh_pipeline( &self, desc: &[MeshPipelineDescriptor](struct.MeshPipelineDescriptor.html "struct wgpu::MeshPipelineDescriptor")<'_>, ) -> [RenderPipeline](struct.RenderPipeline.html "struct wgpu::RenderPipeline")

Creates a mesh shader based [`RenderPipeline`](struct.RenderPipeline.html "struct wgpu::RenderPipeline").

[Source](../src/wgpu/api/device.rs.html#270-273)

#### pub fn create_compute_pipeline( &self, desc: &[ComputePipelineDescriptor](struct.ComputePipelineDescriptor.html "struct wgpu::ComputePipelineDescriptor")<'_>, ) -> [ComputePipeline](struct.ComputePipeline.html "struct wgpu::ComputePipeline")

Creates a [`ComputePipeline`](struct.ComputePipeline.html "struct wgpu::ComputePipeline").

[Source](../src/wgpu/api/device.rs.html#277-288)

#### pub fn create_buffer(&self, desc: &[BufferDescriptor](type.BufferDescriptor.html "type wgpu::BufferDescriptor")<'_>) -> [Buffer](struct.Buffer.html "struct wgpu::Buffer")

Creates a [`Buffer`](struct.Buffer.html "struct wgpu::Buffer").

[Source](../src/wgpu/api/device.rs.html#294-305)

#### pub fn create_texture(&self, desc: &[TextureDescriptor](type.TextureDescriptor.html "type wgpu::TextureDescriptor")<'_>) -> [Texture](struct.Texture.html "struct wgpu::Texture")

Creates a new [`Texture`](struct.Texture.html "struct wgpu::Texture").

`desc` specifies the general format of the texture.

[Source](../src/wgpu/api/device.rs.html#341-364)

#### pub unsafe fn create_texture_from_hal<A: [Api](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html "trait wgpu_hal::Api")>( &self, hal_texture: A::[Texture](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html#associatedtype.Texture "type wgpu_hal::Api::Texture"), desc: &[TextureDescriptor](type.TextureDescriptor.html "type wgpu::TextureDescriptor")<'_>, initial_state: [TextureUses](struct.TextureUses.html "struct wgpu::TextureUses"), ) -> [Texture](struct.Texture.html "struct wgpu::Texture")

Available on **`wgpu_core`** only.

Creates a [`Texture`](struct.Texture.html "struct wgpu::Texture") from a wgpu-hal Texture.

##### §Types

The type of `A::Texture` depends on the backend:

  * [`hal::api::Vulkan`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Api.html "struct wgpu_hal::vulkan::Api") uses [`hal::vulkan::Texture`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Texture.html "struct wgpu_hal::vulkan::Texture")
  * `hal::api::Metal` uses `hal::metal::Texture`
  * `hal::api::Dx12` uses `hal::dx12::Texture`
  * [`hal::api::Gles`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Api.html "struct wgpu_hal::gles::Api") uses [`hal::gles::Texture`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Texture.html "struct wgpu_hal::gles::Texture")

On [`Backend::BrowserWebGpu`](enum.Backend.html#variant.BrowserWebGpu "variant wgpu::Backend::BrowserWebGpu"), use `Device::create_texture_from_webgpu_handle()` instead.

##### §`initial_state`

If the resource has already been initialized, `initial_state` should be set to the [`wgt::TextureUses`](struct.TextureUses.html "struct wgpu::TextureUses") state of the wrapped resource. It will be used as the source state (`oldLayout` / `StateBefore`) of the first barrier emitted on the texture.

If the resource has not been initialized (or if the existing contents may be discarded), `initial_state` may be set to `TextureUses::UNINITIALIZED`.

##### §Safety

  * `hal_texture` must be created from this device internal handle
  * `hal_texture` must be created respecting `desc`
  * `hal_texture` must be initialized
  * `initial_state`, if it is not `TextureUses::UNINITIALIZED`, must match the actual driver-side layout/state of the wrapped resource at the moment of wrap.

[Source](../src/wgpu/api/device.rs.html#432-442)

#### pub fn create_external_texture( &self, desc: &[ExternalTextureDescriptor](type.ExternalTextureDescriptor.html "type wgpu::ExternalTextureDescriptor")<'_>, planes: &[&[TextureView](struct.TextureView.html "struct wgpu::TextureView")], ) -> [ExternalTexture](struct.ExternalTexture.html "struct wgpu::ExternalTexture")

Creates a new [`ExternalTexture`](struct.ExternalTexture.html "struct wgpu::ExternalTexture").

[Source](../src/wgpu/api/device.rs.html#463-483)

#### pub unsafe fn create_buffer_from_hal<A: [Api](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html "trait wgpu_hal::Api")>( &self, hal_buffer: A::[Buffer](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html#associatedtype.Buffer "type wgpu_hal::Api::Buffer"), desc: &[BufferDescriptor](type.BufferDescriptor.html "type wgpu::BufferDescriptor")<'_>, ) -> [Buffer](struct.Buffer.html "struct wgpu::Buffer")

Available on **`wgpu_core`** only.

Creates a [`Buffer`](struct.Buffer.html "struct wgpu::Buffer") from a wgpu-hal Buffer.

##### §Types

The type of `A::Buffer` depends on the backend:

  * [`hal::api::Vulkan`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Api.html "struct wgpu_hal::vulkan::Api") uses [`hal::vulkan::Buffer`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Buffer.html "struct wgpu_hal::vulkan::Buffer")
  * `hal::api::Metal` uses `hal::metal::Buffer`
  * `hal::api::Dx12` uses `hal::dx12::Buffer`
  * [`hal::api::Gles`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Api.html "struct wgpu_hal::gles::Api") uses [`hal::gles::Buffer`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Buffer.html "struct wgpu_hal::gles::Buffer")

##### §Safety

  * `hal_buffer` must be created from this device internal handle
  * `hal_buffer` must be created respecting `desc`
  * `hal_buffer` must be initialized
  * `hal_buffer` must not have zero size

[Source](../src/wgpu/api/device.rs.html#489-492)

#### pub fn create_sampler(&self, desc: &[SamplerDescriptor](type.SamplerDescriptor.html "type wgpu::SamplerDescriptor")<'_>) -> [Sampler](struct.Sampler.html "struct wgpu::Sampler")

Creates a new [`Sampler`](struct.Sampler.html "struct wgpu::Sampler").

`desc` specifies the behavior of the sampler.

[Source](../src/wgpu/api/device.rs.html#496-503)

#### pub fn create_query_set(&self, desc: &[QuerySetDescriptor](type.QuerySetDescriptor.html "type wgpu::QuerySetDescriptor")<'_>) -> [QuerySet](struct.QuerySet.html "struct wgpu::QuerySet")

Creates a new [`QuerySet`](struct.QuerySet.html "struct wgpu::QuerySet").

[Source](../src/wgpu/api/device.rs.html#506-508)

#### pub fn on_uncaptured_error(&self, handler: [Arc](https://doc.rust-lang.org/nightly/alloc/rcs/arc/struct.Arc.html "struct alloc::rcs::arc::Arc")<dyn [UncapturedErrorHandler](trait.UncapturedErrorHandler.html "trait wgpu::UncapturedErrorHandler")>)

Set a callback which will be called for all errors that are not handled in error scopes.

[Source](../src/wgpu/api/device.rs.html#542-550)

#### pub fn push_error_scope(&self, filter: [ErrorFilter](enum.ErrorFilter.html "enum wgpu::ErrorFilter")) -> [ErrorScopeGuard](struct.ErrorScopeGuard.html "struct wgpu::ErrorScopeGuard")

Push an error scope on this device’s thread-local error scope stack. All operations on this device, or on resources created from this device, will have their errors captured by this scope until the scope is popped.

Scopes must be popped in reverse order to their creation. If a guard is dropped without being `pop()`ped, the scope will be popped, and the captured errors will be dropped.

Multiple error scopes may be active at one time, forming a stack. Each error will be reported to the inner-most scope that matches its filter.

With the `std` feature enabled, this stack is **thread-local**. Without, this is **global** to all threads.

    let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    
    // ...
    // do work that may produce validation errors
    // ...
    
    // pop the error scope and get a future for the result
    let error_future = error_scope.pop();
    
    // await the future to get the error, if any
    let error = error_future.await;

[Source](../src/wgpu/api/device.rs.html#580-582)

#### pub unsafe fn start_graphics_debugger_capture(&self)

Starts a capture in the attached graphics debugger.

This behaves differently depending on which graphics debugger is attached:

  * Renderdoc: Calls [`StartFrameCapture(device, NULL)`](https://renderdoc.org/docs/in_application_api.html#_CPPv417StartFrameCapture23RENDERDOC_DevicePointer22RENDERDOC_WindowHandle).
  * Xcode: Creates a capture with [`MTLCaptureManager`](https://developer.apple.com/documentation/metal/mtlcapturemanager).
  * None: No action is taken.

##### §Safety

  * There should not be any other captures currently active.
  * All other safety rules are defined by the graphics debugger, see the documentation for the specific debugger.
  * In general, graphics debuggers can easily cause crashes, so this isn’t ever guaranteed to be sound.

##### §Tips

  * Debuggers need to capture both the recording of the commands and the submission of the commands to the GPU. Try to wrap all of your gpu work in a capture.
  * If you encounter issues, try waiting for the GPU to finish all work before stopping the capture.

[Source](../src/wgpu/api/device.rs.html#609-611)

#### pub unsafe fn stop_graphics_debugger_capture(&self)

Stops the current capture in the attached graphics debugger.

This behaves differently depending on which graphics debugger is attached:

  * Renderdoc: Calls [`EndFrameCapture(device, NULL)`](https://renderdoc.org/docs/in_application_api.html#_CPPv415EndFrameCapture23RENDERDOC_DevicePointer22RENDERDOC_WindowHandle).
  * Xcode: Stops the capture with [`MTLCaptureManager`](https://developer.apple.com/documentation/metal/mtlcapturemanager).
  * None: No action is taken.

##### §Safety

  * There should be a capture currently active.
  * All other safety rules are defined by the graphics debugger, see the documentation for the specific debugger.
  * In general, graphics debuggers can easily cause crashes, so this isn’t ever guaranteed to be sound.

##### §Tips

  * If you encounter issues, try to submit all work to the GPU, and waiting for that work to finish before stopping the capture.

[Source](../src/wgpu/api/device.rs.html#620-622)

#### pub fn get_internal_counters(&self) -> [InternalCounters](struct.InternalCounters.html "struct wgpu::InternalCounters")

Query internal counters from the native backend for debugging purposes.

Some backends may not set all counters, or may not set any counter at all. The `counters` cargo feature must be enabled for any counter to be set.

If a counter is not set, its contains its default value (zero).

[Source](../src/wgpu/api/device.rs.html#630-632)

#### pub fn generate_allocator_report(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[AllocatorReport](struct.AllocatorReport.html "struct wgpu::AllocatorReport")>

Generate an GPU memory allocation report if the underlying backend supports it.

Backends that do not support producing these reports return `None`. A backend may Support it and still return `None` if it is not using performing sub-allocation, for example as a workaround for driver issues.

[Source](../src/wgpu/api/device.rs.html#668-673)

#### pub unsafe fn as_hal<A: [Api](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html "trait wgpu_hal::Api")>( &self, ) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<impl [Deref](https://doc.rust-lang.org/nightly/core/ops/deref/trait.Deref.html "trait core::ops::deref::Deref")<Target = A::[Device](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html#associatedtype.Device "type wgpu_hal::Api::Device")> \+ [WasmNotSendSync](trait.WasmNotSendSync.html "trait wgpu::WasmNotSendSync")>

Available on **`wgpu_core`** only.

Get the [`wgpu_hal`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/index.html "mod wgpu_hal") device from this `Device`.

Find the Api struct corresponding to the active backend in [`wgpu_hal::api`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/api/index.html "mod wgpu_hal::api"), and pass that struct to the to the `A` type parameter.

Returns a guard that dereferences to the type of the hal backend which implements [`A::Device`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html#associatedtype.Device "associated type wgpu_hal::Api::Device").

##### §Types

The returned type depends on the backend:

  * [`hal::api::Vulkan`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Api.html "struct wgpu_hal::vulkan::Api") uses [`hal::vulkan::Device`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Device.html "struct wgpu_hal::vulkan::Device")
  * `hal::api::Metal` uses `hal::metal::Device`
  * `hal::api::Dx12` uses `hal::dx12::Device`
  * [`hal::api::Gles`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Api.html "struct wgpu_hal::gles::Api") uses [`hal::gles::Device`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Device.html "struct wgpu_hal::gles::Device")

##### §Errors

This method will return None if:

  * The device is not from the backend specified by `A`.
  * The device is from the `webgpu` or `custom` backend.

On the `webgpu` backend, use `as_webgpu` instead.

##### §Safety

  * The returned resource must not be destroyed unless the guard is the last reference to it and it is not in use by the GPU. The guard and handle may be dropped at any time however.
  * All the safety requirements of wgpu-hal must be upheld.

[Source](../src/wgpu/api/device.rs.html#676-678)

#### pub fn destroy(&self)

Destroy this device.

[Source](../src/wgpu/api/device.rs.html#681-686)

#### pub fn set_device_lost_callback( &self, callback: impl [Fn](https://doc.rust-lang.org/nightly/core/ops/function/trait.Fn.html "trait core::ops::function::Fn")([DeviceLostReason](enum.DeviceLostReason.html "enum wgpu::DeviceLostReason"), [String](https://doc.rust-lang.org/nightly/alloc/string/struct.String.html "struct alloc::string::String")) + [Send](https://doc.rust-lang.org/nightly/core/marker/trait.Send.html "trait core::marker::Send") \+ 'static, )

Set a DeviceLostCallback on this device.

[Source](../src/wgpu/api/device.rs.html#726-732)

#### pub unsafe fn create_pipeline_cache( &self, desc: &[PipelineCacheDescriptor](struct.PipelineCacheDescriptor.html "struct wgpu::PipelineCacheDescriptor")<'_>, ) -> [PipelineCache](struct.PipelineCache.html "struct wgpu::PipelineCache")

Create a [`PipelineCache`](struct.PipelineCache.html "struct wgpu::PipelineCache") with initial data

This can be passed to [`Device::create_compute_pipeline`](struct.Device.html#method.create_compute_pipeline "method wgpu::Device::create_compute_pipeline") and [`Device::create_render_pipeline`](struct.Device.html#method.create_render_pipeline "method wgpu::Device::create_render_pipeline") to either accelerate these or add the cache results from those.

##### §Safety

If the `data` field of `desc` is set, it must have previously been returned from a call to [`PipelineCache::get_data`](struct.PipelineCache.html#method.get_data "method wgpu::PipelineCache::get_data")1. This `data` will only be used if it came from an adapter with the same [`util::pipeline_cache_key`](util/fn.pipeline_cache_key.html "fn wgpu::util::pipeline_cache_key"). This _is_ compatible across wgpu versions, as any data format change will be accounted for.

It is _not_ supported to bring caches from previous direct uses of backend APIs into this method.

##### §Errors

Returns an error value if:

  * the [`PIPELINE_CACHE`](struct.Features.html#associatedconstant.PIPELINE_CACHE "associated constant wgpu::Features::PIPELINE_CACHE") feature is not enabled
  * this device is invalid; or
  * the device is out of memory

This method also returns an error value if:

  * The `fallback` field on `desc` is false; and
  * the `data` provided would not be used2

If an error value is used in subsequent calls, default caching will be used.

* * *

  1. We do recognise that saving this data to disk means this condition is impossible to fully prove. Consider the risks for your own application in this case. ↩

  2. This data may be not used if: the data was produced by a prior version of wgpu; or was created for an incompatible adapter, or there was a GPU driver update. In some cases, the data might not be used and a real value is returned, this is left to the discretion of GPU drivers. ↩

[Source](../src/wgpu/api/device.rs.html#736-786)§

### impl [Device](struct.Device.html "struct wgpu::Device")

[`Features::EXPERIMENTAL_RAY_QUERY`](struct.Features.html#associatedconstant.EXPERIMENTAL_RAY_QUERY "associated constant wgpu::Features::EXPERIMENTAL_RAY_QUERY") must be enabled on the device in order to call these functions.

[Source](../src/wgpu/api/device.rs.html#754-765)

#### pub fn create_blas( &self, desc: &[CreateBlasDescriptor](type.CreateBlasDescriptor.html "type wgpu::CreateBlasDescriptor")<'_>, sizes: [BlasGeometrySizeDescriptors](type.BlasGeometrySizeDescriptors.html "type wgpu::BlasGeometrySizeDescriptors"), ) -> [Blas](struct.Blas.html "struct wgpu::Blas")

Create a bottom level acceleration structure, used inside a top level acceleration structure for ray tracing.

  * `desc`: The descriptor of the acceleration structure.
  * `sizes`: Size descriptor limiting what can be built into the acceleration structure.

##### §Validation

If any of the following is not satisfied a validation error is generated

The device _**must**_ have [`Features::EXPERIMENTAL_RAY_QUERY`](struct.Features.html#associatedconstant.EXPERIMENTAL_RAY_QUERY "associated constant wgpu::Features::EXPERIMENTAL_RAY_QUERY") enabled. if `sizes` is [`BlasGeometrySizeDescriptors::Triangles`](type.BlasGeometrySizeDescriptors.html#variant.Triangles "variant wgpu::BlasGeometrySizeDescriptors::Triangles") then the following must be satisfied

  * For every geometry descriptor (for the purposes this is called `geo_desc`) of `sizes.descriptors` the following must be satisfied: 
    * `geo_desc.vertex_format` must be within allowed formats (allowed formats for a given feature set may be queried with [`Features::allowed_vertex_formats_for_blas`](struct.Features.html#method.allowed_vertex_formats_for_blas "method wgpu::Features::allowed_vertex_formats_for_blas")).
    * Both or neither of `geo_desc.index_format` and `geo_desc.index_count` must be provided.

[Source](../src/wgpu/api/device.rs.html#777-785)

#### pub fn create_tlas(&self, desc: &[CreateTlasDescriptor](type.CreateTlasDescriptor.html "type wgpu::CreateTlasDescriptor")<'_>) -> [Tlas](struct.Tlas.html "struct wgpu::Tlas")

Create a top level acceleration structure, used for ray tracing.

  * `desc`: The descriptor of the acceleration structure.

##### §Validation

If any of the following is not satisfied a validation error is generated

The device _**must**_ have [`Features::EXPERIMENTAL_RAY_QUERY`](struct.Features.html#associatedconstant.EXPERIMENTAL_RAY_QUERY "associated constant wgpu::Features::EXPERIMENTAL_RAY_QUERY") enabled.

## Trait Implementations§

[Source](../src/wgpu/api/device.rs.html#19)§

### impl [Clone](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html "trait core::clone::Clone") for [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/api/device.rs.html#19)§

#### fn [clone](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html#tymethod.clone)(&self) -> Self

Returns a duplicate of the value. [Read more](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html#tymethod.clone)

1.0.0 (const: [unstable](https://github.com/rust-lang/rust/issues/142757 "Tracking issue for const_clone")) · [Source](https://doc.rust-lang.org/nightly/src/core/clone.rs.html#245-247)§

#### fn [clone_from](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html#method.clone_from)(&mut self, source: &Self)

Performs copy-assignment from `source`. [Read more](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html#method.clone_from)

[Source](../src/wgpu/api/device.rs.html#19)§

### impl [Debug](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html "trait core::fmt::Debug") for [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/api/device.rs.html#19)§

#### fn [fmt](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html#tymethod.fmt)(&self, f: &mut [Formatter](https://doc.rust-lang.org/nightly/core/fmt/struct.Formatter.html "struct core::fmt::Formatter")<'_>) -> [Result](https://doc.rust-lang.org/nightly/core/fmt/type.Result.html "type core::fmt::Result")

Formats the value using the given formatter. [Read more](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html#tymethod.fmt)

[Source](../src/wgpu/util/device.rs.html#39-168)§

### impl [DeviceExt](util/trait.DeviceExt.html "trait wgpu::util::DeviceExt") for [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/util/device.rs.html#40-79)§

#### fn [create_buffer_init](util/trait.DeviceExt.html#tymethod.create_buffer_init)(&self, descriptor: &[BufferInitDescriptor](util/struct.BufferInitDescriptor.html "struct wgpu::util::BufferInitDescriptor")<'_>) -> [Buffer](struct.Buffer.html "struct wgpu::Buffer")

Creates a [Buffer](struct.Buffer.html "struct wgpu::Buffer") with data to initialize it.

[Source](../src/wgpu/util/device.rs.html#81-167)§

#### fn [create_texture_with_data](util/trait.DeviceExt.html#tymethod.create_texture_with_data)( &self, queue: &[Queue](struct.Queue.html "struct wgpu::Queue"), desc: &[TextureDescriptor](type.TextureDescriptor.html "type wgpu::TextureDescriptor")<'_>, order: [TextureDataOrder](util/enum.TextureDataOrder.html "enum wgpu::util::TextureDataOrder"), data: &[[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html)], ) -> [Texture](struct.Texture.html "struct wgpu::Texture")

Upload an entire texture and its mipmaps from a source buffer. [Read more](util/trait.DeviceExt.html#tymethod.create_texture_with_data)

[Source](../src/wgpu/api/device.rs.html#26)§

### impl [Eq](https://doc.rust-lang.org/nightly/core/cmp/trait.Eq.html "trait core::cmp::Eq") for [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/api/device.rs.html#26)§

### impl [Hash](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html "trait core::hash::Hash") for [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/api/device.rs.html#26)§

#### fn [hash](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html#tymethod.hash)<H: [Hasher](https://doc.rust-lang.org/nightly/core/hash/trait.Hasher.html "trait core::hash::Hasher")>(&self, state: [&mut H](https://doc.rust-lang.org/nightly/std/primitive.reference.html))

Feeds this value into the given [`Hasher`](https://doc.rust-lang.org/nightly/core/hash/trait.Hasher.html "trait core::hash::Hasher"). [Read more](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html#tymethod.hash)

1.3.0 · [Source](https://doc.rust-lang.org/nightly/src/core/hash/mod.rs.html#234-236)§

#### fn [hash_slice](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html#method.hash_slice)<H>(data: &[Self], state: [&mut H](https://doc.rust-lang.org/nightly/std/primitive.reference.html))

where H: [Hasher](https://doc.rust-lang.org/nightly/core/hash/trait.Hasher.html "trait core::hash::Hasher"), Self: [Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

Feeds a slice of this type into the given [`Hasher`](https://doc.rust-lang.org/nightly/core/hash/trait.Hasher.html "trait core::hash::Hasher"). [Read more](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html#method.hash_slice)

[Source](../src/wgpu/api/device.rs.html#26)§

### impl [Ord](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html "trait core::cmp::Ord") for [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/api/device.rs.html#26)§

#### fn [cmp](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#tymethod.cmp)(&self, other: &Self) -> [Ordering](https://doc.rust-lang.org/nightly/core/cmp/enum.Ordering.html "enum core::cmp::Ordering")

This method returns an [`Ordering`](https://doc.rust-lang.org/nightly/core/cmp/enum.Ordering.html "enum core::cmp::Ordering") between `self` and `other`. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#tymethod.cmp)

1.21.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#1097-1099)§

#### fn [max](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#method.max)(self, other: Self) -> Self

where Self: [Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

Compares and returns the maximum of two values. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#method.max)

1.21.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#1136-1138)§

#### fn [min](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#method.min)(self, other: Self) -> Self

where Self: [Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

Compares and returns the minimum of two values. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#method.min)

1.50.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#1162-1164)§

#### fn [clamp](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#method.clamp)(self, min: Self, max: Self) -> Self

where Self: [Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

Restrict a value to a certain interval. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#method.clamp)

[Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#1197-1200)§

#### fn [clamp_to](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#method.clamp_to)<R>(self, range: R) -> Self

where Self: [Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"), R: [ClampBounds](https://doc.rust-lang.org/nightly/core/cmp/clamp/trait.ClampBounds.html "trait core::cmp::clamp::ClampBounds")<Self>,

🔬This is a nightly-only experimental API. (`clamp_to`)

Restrict a value to a certain range. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html#method.clamp_to)

[Source](../src/wgpu/api/device.rs.html#26)§

### impl [PartialEq](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html "trait core::cmp::PartialEq") for [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/api/device.rs.html#26)§

#### fn [eq](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html#tymethod.eq)(&self, other: &Self) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Equality operator `==`. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html#tymethod.eq)

1.0.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#278)§

#### fn [ne](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html#method.ne)(&self, other: [&Rhs](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Inequality operator `!=`. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html#method.ne)

[Source](../src/wgpu/api/device.rs.html#26)§

### impl [PartialOrd](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html "trait core::cmp::PartialOrd") for [Device](struct.Device.html "struct wgpu::Device")

[Source](../src/wgpu/api/device.rs.html#26)§

#### fn [partial_cmp](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#tymethod.partial_cmp)(&self, other: &Self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[Ordering](https://doc.rust-lang.org/nightly/core/cmp/enum.Ordering.html "enum core::cmp::Ordering")>

This method returns an ordering between `self` and `other` values if one exists. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#tymethod.partial_cmp)

1.0.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#1502)§

#### fn [lt](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#method.lt)(&self, other: [&Rhs](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Tests less than (for `self` and `other`) and is used by the `<` operator. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#method.lt)

1.0.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#1520)§

#### fn [le](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#method.le)(&self, other: [&Rhs](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Tests less than or equal to (for `self` and `other`) and is used by the `<=` operator. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#method.le)

1.0.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#1538)§

#### fn [gt](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#method.gt)(&self, other: [&Rhs](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Tests greater than (for `self` and `other`) and is used by the `>` operator. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#method.gt)

1.0.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#1556)§

#### fn [ge](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#method.ge)(&self, other: [&Rhs](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Tests greater than or equal to (for `self` and `other`) and is used by the `>=` operator. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html#method.ge)

## Auto Trait Implementations§

§

### impl ![RefUnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.RefUnwindSafe.html "trait core::panic::unwind_safe::RefUnwindSafe") for [Device](struct.Device.html "struct wgpu::Device")

§

### impl ![UnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.UnwindSafe.html "trait core::panic::unwind_safe::UnwindSafe") for [Device](struct.Device.html "struct wgpu::Device")

§

### impl [Freeze](https://doc.rust-lang.org/nightly/core/marker/trait.Freeze.html "trait core::marker::Freeze") for [Device](struct.Device.html "struct wgpu::Device")

§

### impl [Send](https://doc.rust-lang.org/nightly/core/marker/trait.Send.html "trait core::marker::Send") for [Device](struct.Device.html "struct wgpu::Device")

§

### impl [Sync](https://doc.rust-lang.org/nightly/core/marker/trait.Sync.html "trait core::marker::Sync") for [Device](struct.Device.html "struct wgpu::Device")

§

### impl [Unpin](https://doc.rust-lang.org/nightly/core/marker/trait.Unpin.html "trait core::marker::Unpin") for [Device](struct.Device.html "struct wgpu::Device")

§

### impl [UnsafeUnpin](https://doc.rust-lang.org/nightly/core/marker/trait.UnsafeUnpin.html "trait core::marker::UnsafeUnpin") for [Device](struct.Device.html "struct wgpu::Device")

## Blanket Implementations§

[Source](https://doc.rust-lang.org/nightly/src/core/any.rs.html#142)§

### impl<T> [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any") for T

where T: 'static + ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://doc.rust-lang.org/nightly/src/core/any.rs.html#143)§

#### fn [type_id](https://doc.rust-lang.org/nightly/core/any/trait.Any.html#tymethod.type_id)(&self) -> [TypeId](https://doc.rust-lang.org/nightly/core/any/struct.TypeId.html "struct core::any::TypeId")

Gets the `TypeId` of `self`. [Read more](https://doc.rust-lang.org/nightly/core/any/trait.Any.html#tymethod.type_id)

[Source](../src/wgpu/dispatch.rs.html#83-87)§

### impl<T> [AsAny](custom/trait.AsAny.html "trait wgpu::custom::AsAny") for T

where T: 'static,

[Source](../src/wgpu/dispatch.rs.html#84-86)§

#### fn [as_any](custom/trait.AsAny.html#tymethod.as_any)(&self) -> &(dyn [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any") \+ 'static)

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

[Source](https://doc.rust-lang.org/nightly/src/core/clone.rs.html#648)§

### impl<T> [CloneToUninit](https://doc.rust-lang.org/nightly/core/clone/trait.CloneToUninit.html "trait core::clone::CloneToUninit") for T

where T: [Clone](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html "trait core::clone::Clone"),

[Source](https://doc.rust-lang.org/nightly/src/core/clone.rs.html#650)§

#### unsafe fn [clone_to_uninit](https://doc.rust-lang.org/nightly/core/clone/trait.CloneToUninit.html#tymethod.clone_to_uninit)(&self, dest: [*mut ](https://doc.rust-lang.org/nightly/std/primitive.pointer.html)[u8](https://doc.rust-lang.org/nightly/std/primitive.u8.html))

🔬This is a nightly-only experimental API. (`clone_to_uninit`)

Performs copy-assignment from `self` to `dest`. [Read more](https://doc.rust-lang.org/nightly/core/clone/trait.CloneToUninit.html#tymethod.clone_to_uninit)

[Source](../src/wgpu/dispatch.rs.html#90)§

### impl<T> [CommonTraits](custom/trait.CommonTraits.html "trait wgpu::custom::CommonTraits") for T

where T: [AsAny](custom/trait.AsAny.html "trait wgpu::custom::AsAny") \+ [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any") \+ [Debug](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html "trait core::fmt::Debug") \+ [WasmNotSendSync](trait.WasmNotSendSync.html "trait wgpu::WasmNotSendSync"),

[Source](https://docs.rs/equivalent/1.0.2/x86_64-unknown-linux-gnu/src/equivalent/lib.rs.html#104-107)§

### impl<Q, K> [Comparable](https://docs.rs/equivalent/1.0.2/x86_64-unknown-linux-gnu/equivalent/trait.Comparable.html "trait equivalent::Comparable")<K> for Q

where Q: [Ord](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html "trait core::cmp::Ord") \+ ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"), K: [Borrow](https://doc.rust-lang.org/nightly/core/borrow/trait.Borrow.html "trait core::borrow::Borrow")<Q> \+ ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://docs.rs/equivalent/1.0.2/x86_64-unknown-linux-gnu/src/equivalent/lib.rs.html#110)§

#### fn [compare](https://docs.rs/equivalent/1.0.2/x86_64-unknown-linux-gnu/equivalent/trait.Comparable.html#tymethod.compare)(&self, key: [&K](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [Ordering](https://doc.rust-lang.org/nightly/core/cmp/enum.Ordering.html "enum core::cmp::Ordering")

Compare self to `key` and return their ordering.

[Source](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/src/khronos_egl/lib.rs.html#148)§

### impl<T> [Downcast](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/khronos_egl/trait.Downcast.html "trait khronos_egl::Downcast")<T> for T

[Source](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/src/khronos_egl/lib.rs.html#149)§

#### fn [downcast](https://docs.rs/khronos-egl/6.0.0/x86_64-unknown-linux-gnu/khronos_egl/trait.Downcast.html#tymethod.downcast)(&self) -> [&T](https://doc.rust-lang.org/nightly/std/primitive.reference.html)

[Source](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/src/hashbrown/lib.rs.html#151-154)§

### impl<Q, K> [Equivalent](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/hashbrown/trait.Equivalent.html "trait hashbrown::Equivalent")<K> for Q

where Q: [Eq](https://doc.rust-lang.org/nightly/core/cmp/trait.Eq.html "trait core::cmp::Eq") \+ ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"), K: [Borrow](https://doc.rust-lang.org/nightly/core/borrow/trait.Borrow.html "trait core::borrow::Borrow")<Q> \+ ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/src/hashbrown/lib.rs.html#156)§

#### fn [equivalent](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/hashbrown/trait.Equivalent.html#tymethod.equivalent)(&self, key: [&K](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Checks if this value is equivalent to the given key. [Read more](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/hashbrown/trait.Equivalent.html#tymethod.equivalent)

[Source](https://docs.rs/equivalent/1.0.2/x86_64-unknown-linux-gnu/src/equivalent/lib.rs.html#82-85)§

### impl<Q, K> [Equivalent](https://docs.rs/equivalent/1.0.2/x86_64-unknown-linux-gnu/equivalent/trait.Equivalent.html "trait equivalent::Equivalent")<K> for Q

where Q: [Eq](https://doc.rust-lang.org/nightly/core/cmp/trait.Eq.html "trait core::cmp::Eq") \+ ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"), K: [Borrow](https://doc.rust-lang.org/nightly/core/borrow/trait.Borrow.html "trait core::borrow::Borrow")<Q> \+ ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://docs.rs/equivalent/1.0.2/x86_64-unknown-linux-gnu/src/equivalent/lib.rs.html#88)§

#### fn [equivalent](https://docs.rs/equivalent/1.0.2/x86_64-unknown-linux-gnu/equivalent/trait.Equivalent.html#tymethod.equivalent)(&self, key: [&K](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Compare self to `key` and return `true` if they are equal.

[Source](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/src/hashbrown/lib.rs.html#166-169)§

### impl<Q, K> [Equivalent](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/hashbrown/trait.Equivalent.html "trait hashbrown::Equivalent")<K> for Q

where Q: [Eq](https://doc.rust-lang.org/nightly/core/cmp/trait.Eq.html "trait core::cmp::Eq") \+ ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"), K: [Borrow](https://doc.rust-lang.org/nightly/core/borrow/trait.Borrow.html "trait core::borrow::Borrow")<Q> \+ ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/src/hashbrown/lib.rs.html#171)§

#### fn [equivalent](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/hashbrown/trait.Equivalent.html#tymethod.equivalent)(&self, key: [&K](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Checks if this value is equivalent to the given key. [Read more](https://docs.rs/hashbrown/0.16.1/x86_64-unknown-linux-gnu/hashbrown/trait.Equivalent.html#tymethod.equivalent)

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

[Source](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/src/either/into_either.rs.html#64)§

### impl<T> [IntoEither](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/into_either/trait.IntoEither.html "trait either::into_either::IntoEither") for T

[Source](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/src/either/into_either.rs.html#29)§

#### fn [into_either](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/into_either/trait.IntoEither.html#method.into_either)(self, into_left: [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)) -> [Either](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html "enum either::Either")<Self, Self> ⓘ

Converts `self` into a [`Left`](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html#variant.Left "variant either::Either::Left") variant of [`Either<Self, Self>`](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html "enum either::Either") if `into_left` is `true`. Converts `self` into a [`Right`](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html#variant.Right "variant either::Either::Right") variant of [`Either<Self, Self>`](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html "enum either::Either") otherwise. [Read more](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/into_either/trait.IntoEither.html#method.into_either)

[Source](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/src/either/into_either.rs.html#55-57)§

#### fn [into_either_with](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/into_either/trait.IntoEither.html#method.into_either_with)<F>(self, into_left: F) -> [Either](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html "enum either::Either")<Self, Self> ⓘ

where F: [FnOnce](https://doc.rust-lang.org/nightly/core/ops/function/trait.FnOnce.html "trait core::ops::function::FnOnce")(&Self) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html),

Converts `self` into a [`Left`](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html#variant.Left "variant either::Either::Left") variant of [`Either<Self, Self>`](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html "enum either::Either") if `into_left(&self)` returns `true`. Converts `self` into a [`Right`](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html#variant.Right "variant either::Either::Right") variant of [`Either<Self, Self>`](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/enum.Either.html "enum either::Either") otherwise. [Read more](https://docs.rs/either/1.16.0/x86_64-unknown-linux-gnu/either/into_either/trait.IntoEither.html#method.into_either_with)

[Source](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/src/zerocopy/pointer/invariant.rs.html#265)§

### impl<T> [Read](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/trait.Read.html "trait zerocopy::pointer::invariant::Read")<[Exclusive](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/enum.Exclusive.html "enum zerocopy::pointer::invariant::Exclusive"), [BecauseExclusive](https://docs.rs/zerocopy/0.8.52/x86_64-unknown-linux-gnu/zerocopy/pointer/invariant/enum.BecauseExclusive.html "enum zerocopy::pointer::invariant::BecauseExclusive")> for T

where T: ?[Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

[Source](https://doc.rust-lang.org/nightly/src/alloc/borrow.rs.html#72-74)§

### impl<T> [ToOwned](https://doc.rust-lang.org/nightly/alloc/borrow/trait.ToOwned.html "trait alloc::borrow::ToOwned") for T

where T: [Clone](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html "trait core::clone::Clone"),

[Source](https://doc.rust-lang.org/nightly/src/alloc/borrow.rs.html#76)§

#### type [Owned](https://doc.rust-lang.org/nightly/alloc/borrow/trait.ToOwned.html#associatedtype.Owned) = T

The resulting type after obtaining ownership.

[Source](https://doc.rust-lang.org/nightly/src/alloc/borrow.rs.html#77)§

#### fn [to_owned](https://doc.rust-lang.org/nightly/alloc/borrow/trait.ToOwned.html#tymethod.to_owned)(&self) -> T

Creates owned data from borrowed data, usually by cloning. [Read more](https://doc.rust-lang.org/nightly/alloc/borrow/trait.ToOwned.html#tymethod.to_owned)

[Source](https://doc.rust-lang.org/nightly/src/alloc/borrow.rs.html#81)§

#### fn [clone_into](https://doc.rust-lang.org/nightly/alloc/borrow/trait.ToOwned.html#method.clone_into)(&self, target: [&mut T](https://doc.rust-lang.org/nightly/std/primitive.reference.html))

Uses borrowed data to replace owned data, usually by cloning. [Read more](https://doc.rust-lang.org/nightly/alloc/borrow/trait.ToOwned.html#method.clone_into)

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

### impl<T> [WasmNotSend](trait.WasmNotSend.html "trait wgpu::WasmNotSend") for T

where T: [Send](https://doc.rust-lang.org/nightly/core/marker/trait.Send.html "trait core::marker::Send"),

[Source](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/src/wgpu_types/send_sync.rs.html#2)§

### impl<T> [WasmNotSendSync](trait.WasmNotSendSync.html "trait wgpu::WasmNotSendSync") for T

where T: [WasmNotSend](trait.WasmNotSend.html "trait wgpu::WasmNotSend") \+ [WasmNotSync](trait.WasmNotSync.html "trait wgpu::WasmNotSync"),

[Source](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/src/wgpu_types/send_sync.rs.html#51)§

### impl<T> [WasmNotSync](trait.WasmNotSync.html "trait wgpu::WasmNotSync") for T

where T: [Sync](https://doc.rust-lang.org/nightly/core/marker/trait.Sync.html "trait core::marker::Sync"),
