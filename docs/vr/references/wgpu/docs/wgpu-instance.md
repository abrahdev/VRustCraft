<!-- Fuente: https://docs.rs/wgpu/30.0.1/wgpu/struct.Instance.html
     Descargado: 2026-12-18. HTML convertido a Markdown (solo documentación). -->

[wgpu](index.html)

# Struct Instance Copy item path

[Source](../src/wgpu/api/instance.rs.html#32-34)

    pub struct Instance { /* private fields */ }

Expand description

Contains the various entry points to start interacting with the system’s GPUs.

This is the first thing you create when using wgpu. Its primary use is to create [`Adapter`](struct.Adapter.html "struct wgpu::Adapter")s and [`Surface`](struct.Surface.html "struct wgpu::Surface")s.

Does not have to be kept alive.

Corresponds to [WebGPU `GPU`](https://gpuweb.github.io/gpuweb/#gpu-interface).

## Implementations§

[Source](../src/wgpu/api/instance.rs.html#55-312)§

### impl [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#63-99)

#### pub fn new(desc: [InstanceDescriptor](struct.InstanceDescriptor.html "struct wgpu::InstanceDescriptor")) -> Self

Create an new instance of wgpu using the given options and enabled backends.

##### §Panics

  * If no backend feature for the active target platform is enabled, this method will panic; see [`Instance::enabled_backend_features()`](struct.Instance.html#method.enabled_backend_features "associated function wgpu::Instance::enabled_backend_features").

[Source](../src/wgpu/api/instance.rs.html#108-130)

#### pub const fn enabled_backend_features() -> [Backends](struct.Backends.html "struct wgpu::Backends")

Returns which backends can be picked for the current build configuration.

The returned set depends on a combination of target platform and enabled features. This does _not_ do any runtime checks and is exclusively based on compile time information.

`InstanceDescriptor::backends` does not need to be a subset of this, but any backend that is not in this set, will not be picked.

[Source](../src/wgpu/api/instance.rs.html#136-138)

#### pub fn wgsl_language_features(&self) -> [WgslLanguageFeatures](struct.WgslLanguageFeatures.html "struct wgpu::WgslLanguageFeatures")

Available on **crate feature`wgsl`** only.

Returns the set of [WGSL language extensions](https://www.w3.org/TR/webgpu/#gpuwgsllanguagefeatures) supported by this instance.

[Source](../src/wgpu/api/instance.rs.html#145-157)

#### pub fn enumerate_adapters( &self, backends: [Backends](struct.Backends.html "struct wgpu::Backends"), ) -> impl [Future](https://doc.rust-lang.org/nightly/core/future/future/trait.Future.html "trait core::future::future::Future")<Output = [Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[Adapter](struct.Adapter.html "struct wgpu::Adapter")>>

Retrieves all available [`Adapter`](struct.Adapter.html "struct wgpu::Adapter")s that match the given [`Backends`](struct.Backends.html "struct wgpu::Backends").

##### §Arguments

  * `backends` \- Backends from which to enumerate adapters.

[Source](../src/wgpu/api/instance.rs.html#167-173)

#### pub fn request_adapter( &self, options: &[RequestAdapterOptions](type.RequestAdapterOptions.html "type wgpu::RequestAdapterOptions")<'_, '_>, ) -> impl [Future](https://doc.rust-lang.org/nightly/core/future/future/trait.Future.html "trait core::future::future::Future")<Output = [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Adapter](struct.Adapter.html "struct wgpu::Adapter"), [RequestAdapterError](enum.RequestAdapterError.html "enum wgpu::RequestAdapterError")>> \+ [WasmNotSend](trait.WasmNotSend.html "trait wgpu::WasmNotSend")

Retrieves an [`Adapter`](struct.Adapter.html "struct wgpu::Adapter") which matches the given [`RequestAdapterOptions`](type.RequestAdapterOptions.html "type wgpu::RequestAdapterOptions").

Some options are “soft”, so treated as non-mandatory. Others are “hard”.

If no adapters are found that satisfy all the “hard” options, an error is returned.

When targeting WebGL2, a [`compatible_surface`](type.RequestAdapterOptions.html#structfield.compatible_surface "field wgpu::RequestAdapterOptions::compatible_surface") must be specified; using `RequestAdapterOptions::default()` will not succeed.

[Source](../src/wgpu/api/instance.rs.html#184-259)

#### pub fn create_surface<'window>( &self, target: impl [Into](https://doc.rust-lang.org/nightly/core/convert/trait.Into.html "trait core::convert::Into")<[SurfaceTarget](enum.SurfaceTarget.html "enum wgpu::SurfaceTarget")<'window>>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Surface](struct.Surface.html "struct wgpu::Surface")<'window>, [CreateSurfaceError](struct.CreateSurfaceError.html "struct wgpu::CreateSurfaceError")>

Creates a new surface targeting a given window/canvas/surface/etc..

Internally, this creates surfaces for all backends that are enabled for this instance.

See [`SurfaceTarget`](enum.SurfaceTarget.html "enum wgpu::SurfaceTarget") for what targets are supported. See [`Instance::create_surface_unsafe()`](struct.Instance.html#method.create_surface_unsafe "method wgpu::Instance::create_surface_unsafe") for surface creation with unsafe target variants.

Most commonly used are window handles (or provider of windows handles) which can be passed directly as they’re automatically converted to [`SurfaceTarget`](enum.SurfaceTarget.html "enum wgpu::SurfaceTarget").

[Source](../src/wgpu/api/instance.rs.html#271-282)

#### pub unsafe fn create_surface_unsafe<'window>( &self, target: [SurfaceTargetUnsafe](enum.SurfaceTargetUnsafe.html "enum wgpu::SurfaceTargetUnsafe"), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Surface](struct.Surface.html "struct wgpu::Surface")<'window>, [CreateSurfaceError](struct.CreateSurfaceError.html "struct wgpu::CreateSurfaceError")>

Creates a new surface targeting a given window/canvas/surface/etc. using an unsafe target.

Internally, this creates surfaces for all backends that are enabled for this instance.

See [`SurfaceTargetUnsafe`](enum.SurfaceTargetUnsafe.html "enum wgpu::SurfaceTargetUnsafe") for what targets are supported. See [`Instance::create_surface`](struct.Instance.html#method.create_surface "method wgpu::Instance::create_surface") for surface creation with safe target variants.

##### §Safety

  * See respective [`SurfaceTargetUnsafe`](enum.SurfaceTargetUnsafe.html "enum wgpu::SurfaceTargetUnsafe") variants for safety requirements.

[Source](../src/wgpu/api/instance.rs.html#300-302)

#### pub fn poll_all(&self, force_wait: [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Polls all devices.

If `force_wait` is true and this is not running on the web, then this function will block until all in-flight buffers have been mapped and all submitted commands have finished execution.

Return `true` if all devices’ queues are empty, or `false` if there are queue submissions still in flight. (Note that, unless access to all [`Queue`s](struct.Queue.html "struct wgpu::Queue") associated with this [`Instance`](struct.Instance.html "struct wgpu::Instance") is coordinated somehow, this information could be out of date by the time the caller receives it. `Queue`s can be shared between threads, and other threads could submit new work at any time.)

On the web, this is a no-op. `Device`s are automatically polled.

[Source](../src/wgpu/api/instance.rs.html#309-311)

#### pub fn generate_report(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[GlobalReport](https://docs.rs/wgpu-core/30.0.1/x86_64-unknown-linux-gnu/wgpu_core/global/struct.GlobalReport.html "struct wgpu_core::global::GlobalReport")>

Available on **`wgpu_core`** only.

Generates memory report.

Returns `None` if the feature is not supported by the backend which happens only when WebGPU is pre-selected by the instance creation.

[Source](../src/wgpu/api/instance.rs.html#316-405)§

### impl [Instance](struct.Instance.html "struct wgpu::Instance")

Interop with wgpu-hal.

[Source](../src/wgpu/api/instance.rs.html#335-341)

#### pub unsafe fn from_hal<A: [Api](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html "trait wgpu_hal::Api")>(hal_instance: A::[Instance](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html#associatedtype.Instance "type wgpu_hal::Api::Instance")) -> Self

Available on **`wgpu_core`** only.

Create an new instance of wgpu from a wgpu-hal instance. This is often useful when you need to do backend specific logic, or interop with an existing backend instance.

##### §Types

The type of `A::Instance` depends on the backend:

  * [`hal::api::Vulkan`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Api.html "struct wgpu_hal::vulkan::Api") uses [`hal::vulkan::Instance`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Instance.html "struct wgpu_hal::vulkan::Instance")
  * `hal::api::Metal` uses `hal::metal::Instance`
  * `hal::api::Dx12` uses `hal::dx12::Instance`
  * [`hal::api::Gles`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Api.html "struct wgpu_hal::gles::Api") uses [`hal::gles::Instance`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/egl/struct.Instance.html "struct wgpu_hal::gles::egl::Instance")

##### §Safety

  * The `hal_instance` must be a valid and usable instance of the backend specified by `A`.
  * wgpu will act like it has complete ownership of this instance, and will destroy it when the last reference to the instance, internal or external, is dropped.

[Source](../src/wgpu/api/instance.rs.html#372-376)

#### pub unsafe fn as_hal<A: [Api](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html "trait wgpu_hal::Api")>(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<&A::[Instance](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html#associatedtype.Instance "type wgpu_hal::Api::Instance")>

Available on **`wgpu_core`** only.

Get the [`wgpu_hal`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/index.html "mod wgpu_hal") instance from this `Instance`.

Find the Api struct corresponding to the active backend in [`wgpu_hal::api`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/api/index.html "mod wgpu_hal::api"), and pass that struct to the to the `A` type parameter.

Returns a guard that dereferences to the type of the hal backend which implements [`A::Instance`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html#associatedtype.Instance "associated type wgpu_hal::Api::Instance").

##### §Types

  * [`hal::api::Vulkan`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Api.html "struct wgpu_hal::vulkan::Api") uses [`hal::vulkan::Instance`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Instance.html "struct wgpu_hal::vulkan::Instance")
  * `hal::api::Metal` uses `hal::metal::Instance`
  * `hal::api::Dx12` uses `hal::dx12::Instance`
  * [`hal::api::Gles`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Api.html "struct wgpu_hal::gles::Api") uses [`hal::gles::Instance`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/egl/struct.Instance.html "struct wgpu_hal::gles::egl::Instance")

##### §Errors

This method will return None if:

  * The instance is not from the backend specified by `A`.
  * The instance is from the `webgpu` or `custom` backend.

##### §Safety

  * The returned resource must not be destroyed unless the guard is the last reference to it and it is not in use by the GPU. The guard and handle may be dropped at any time however.
  * All the safety requirements of wgpu-hal must be upheld.

[Source](../src/wgpu/api/instance.rs.html#392-404)

#### pub unsafe fn create_adapter_from_hal<A: [Api](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/trait.Api.html "trait wgpu_hal::Api")>( &self, hal_adapter: [ExposedAdapter](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/struct.ExposedAdapter.html "struct wgpu_hal::ExposedAdapter")<A>, ) -> [Adapter](struct.Adapter.html "struct wgpu::Adapter")

Available on **`wgpu_core`** only.

Converts a wgpu-hal [`hal::ExposedAdapter`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/struct.ExposedAdapter.html "struct wgpu_hal::ExposedAdapter") to a wgpu [`Adapter`](struct.Adapter.html "struct wgpu::Adapter").

##### §Types

The type of `hal_adapter.adapter` depends on the backend:

  * [`hal::api::Vulkan`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Api.html "struct wgpu_hal::vulkan::Api") uses [`hal::vulkan::Adapter`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/vulkan/struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")
  * `hal::api::Metal` uses `hal::metal::Adapter`
  * `hal::api::Dx12` uses `hal::dx12::Adapter`
  * [`hal::api::Gles`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Api.html "struct wgpu_hal::gles::Api") uses [`hal::gles::Adapter`](https://docs.rs/wgpu-hal/30.0.1/x86_64-unknown-linux-gnu/wgpu_hal/gles/struct.Adapter.html "struct wgpu_hal::gles::Adapter")

##### §Safety

`hal_adapter` must be created from this instance internal handle.

[Source](../src/wgpu/api/instance.rs.html#409-426)§

### impl [Instance](struct.Instance.html "struct wgpu::Instance")

Interop with wgpu-core.

[Source](../src/wgpu/api/instance.rs.html#419-425)

#### pub unsafe fn from_core(core_instance: [Instance](https://docs.rs/wgpu-core/30.0.1/x86_64-unknown-linux-gnu/wgpu_core/instance/struct.Instance.html "struct wgpu_core::instance::Instance")) -> Self

Available on **`wgpu_core`** only.

Create an new instance of wgpu from a wgpu-core instance.

##### §Arguments

  * `core_instance` \- wgpu-core instance.

##### §Safety

Refer to the creation of wgpu-core Instance.

[Source](../src/wgpu/api/instance.rs.html#430-443)§

### impl [Instance](struct.Instance.html "struct wgpu::Instance")

Interop with custom backends.

[Source](../src/wgpu/api/instance.rs.html#432-436)

#### pub fn from_custom<T: [InstanceInterface](custom/trait.InstanceInterface.html "trait wgpu::custom::InstanceInterface")>(instance: T) -> Self

Available on **`custom`** only.

Creates instance from custom context implementation

[Source](../src/wgpu/api/instance.rs.html#440-442)

#### pub fn as_custom<T: [InstanceInterface](custom/trait.InstanceInterface.html "trait wgpu::custom::InstanceInterface")>(&self) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[&T](https://doc.rust-lang.org/nightly/std/primitive.reference.html)>

Available on **`custom`** only.

Returns custom implementation of Instance (if custom backend and is internally T)

## Trait Implementations§

[Source](../src/wgpu/api/instance.rs.html#31)§

### impl [Clone](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html "trait core::clone::Clone") for [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#31)§

#### fn [clone](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html#tymethod.clone)(&self) -> Self

Returns a duplicate of the value. [Read more](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html#tymethod.clone)

1.0.0 (const: [unstable](https://github.com/rust-lang/rust/issues/142757 "Tracking issue for const_clone")) · [Source](https://doc.rust-lang.org/nightly/src/core/clone.rs.html#245-247)§

#### fn [clone_from](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html#method.clone_from)(&mut self, source: &Self)

Performs copy-assignment from `source`. [Read more](https://doc.rust-lang.org/nightly/core/clone/trait.Clone.html#method.clone_from)

[Source](../src/wgpu/api/instance.rs.html#31)§

### impl [Debug](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html "trait core::fmt::Debug") for [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#31)§

#### fn [fmt](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html#tymethod.fmt)(&self, f: &mut [Formatter](https://doc.rust-lang.org/nightly/core/fmt/struct.Formatter.html "struct core::fmt::Formatter")<'_>) -> [Result](https://doc.rust-lang.org/nightly/core/fmt/type.Result.html "type core::fmt::Result")

Formats the value using the given formatter. [Read more](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html#tymethod.fmt)

[Source](../src/wgpu/api/instance.rs.html#40-53)§

### impl [Default](https://doc.rust-lang.org/nightly/core/default/trait.Default.html "trait core::default::Default") for [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#49-52)§

#### fn [default](https://doc.rust-lang.org/nightly/core/default/trait.Default.html#tymethod.default)() -> Self

Creates a new instance of wgpu with default options.

Backends are set to `Backends::all()`, and FXC is chosen as the `dx12_shader_compiler`.

##### §Panics

If no backend feature for the active target platform is enabled, this method will panic, see [`Instance::enabled_backend_features()`](struct.Instance.html#method.enabled_backend_features "associated function wgpu::Instance::enabled_backend_features").

[Source](../src/wgpu/api/instance.rs.html#38)§

### impl [Eq](https://doc.rust-lang.org/nightly/core/cmp/trait.Eq.html "trait core::cmp::Eq") for [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#38)§

### impl [Hash](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html "trait core::hash::Hash") for [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#38)§

#### fn [hash](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html#tymethod.hash)<H: [Hasher](https://doc.rust-lang.org/nightly/core/hash/trait.Hasher.html "trait core::hash::Hasher")>(&self, state: [&mut H](https://doc.rust-lang.org/nightly/std/primitive.reference.html))

Feeds this value into the given [`Hasher`](https://doc.rust-lang.org/nightly/core/hash/trait.Hasher.html "trait core::hash::Hasher"). [Read more](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html#tymethod.hash)

1.3.0 · [Source](https://doc.rust-lang.org/nightly/src/core/hash/mod.rs.html#234-236)§

#### fn [hash_slice](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html#method.hash_slice)<H>(data: &[Self], state: [&mut H](https://doc.rust-lang.org/nightly/std/primitive.reference.html))

where H: [Hasher](https://doc.rust-lang.org/nightly/core/hash/trait.Hasher.html "trait core::hash::Hasher"), Self: [Sized](https://doc.rust-lang.org/nightly/core/marker/trait.Sized.html "trait core::marker::Sized"),

Feeds a slice of this type into the given [`Hasher`](https://doc.rust-lang.org/nightly/core/hash/trait.Hasher.html "trait core::hash::Hasher"). [Read more](https://doc.rust-lang.org/nightly/core/hash/trait.Hash.html#method.hash_slice)

[Source](../src/wgpu/api/instance.rs.html#38)§

### impl [Ord](https://doc.rust-lang.org/nightly/core/cmp/trait.Ord.html "trait core::cmp::Ord") for [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#38)§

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

[Source](../src/wgpu/api/instance.rs.html#38)§

### impl [PartialEq](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html "trait core::cmp::PartialEq") for [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#38)§

#### fn [eq](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html#tymethod.eq)(&self, other: &Self) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Equality operator `==`. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html#tymethod.eq)

1.0.0 (const: [unstable](https://github.com/rust-lang/rust/issues/143800 "Tracking issue for const_cmp")) · [Source](https://doc.rust-lang.org/nightly/src/core/cmp.rs.html#278)§

#### fn [ne](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html#method.ne)(&self, other: [&Rhs](https://doc.rust-lang.org/nightly/std/primitive.reference.html)) -> [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html)

Inequality operator `!=`. [Read more](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialEq.html#method.ne)

[Source](../src/wgpu/api/instance.rs.html#38)§

### impl [PartialOrd](https://doc.rust-lang.org/nightly/core/cmp/trait.PartialOrd.html "trait core::cmp::PartialOrd") for [Instance](struct.Instance.html "struct wgpu::Instance")

[Source](../src/wgpu/api/instance.rs.html#38)§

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

### impl ![RefUnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.RefUnwindSafe.html "trait core::panic::unwind_safe::RefUnwindSafe") for [Instance](struct.Instance.html "struct wgpu::Instance")

§

### impl ![UnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.UnwindSafe.html "trait core::panic::unwind_safe::UnwindSafe") for [Instance](struct.Instance.html "struct wgpu::Instance")

§

### impl [Freeze](https://doc.rust-lang.org/nightly/core/marker/trait.Freeze.html "trait core::marker::Freeze") for [Instance](struct.Instance.html "struct wgpu::Instance")

§

### impl [Send](https://doc.rust-lang.org/nightly/core/marker/trait.Send.html "trait core::marker::Send") for [Instance](struct.Instance.html "struct wgpu::Instance")

§

### impl [Sync](https://doc.rust-lang.org/nightly/core/marker/trait.Sync.html "trait core::marker::Sync") for [Instance](struct.Instance.html "struct wgpu::Instance")

§

### impl [Unpin](https://doc.rust-lang.org/nightly/core/marker/trait.Unpin.html "trait core::marker::Unpin") for [Instance](struct.Instance.html "struct wgpu::Instance")

§

### impl [UnsafeUnpin](https://doc.rust-lang.org/nightly/core/marker/trait.UnsafeUnpin.html "trait core::marker::UnsafeUnpin") for [Instance](struct.Instance.html "struct wgpu::Instance")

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
