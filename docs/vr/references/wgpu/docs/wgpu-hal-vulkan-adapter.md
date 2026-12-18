<!-- Fuente: https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Adapter.html
     Descargado: 2026-12-18. HTML convertido a Markdown (solo documentación). -->

[wgpu_hal](../index.html)::[vulkan](index.html)

# Struct Adapter Copy item path

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#302-312)

    pub struct Adapter { /* private fields */ }

Available on **`vulkan`** only.

## Implementations§

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2499-3068)§

### impl [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2500-2502)

#### pub fn raw_physical_device(&self) -> [PhysicalDevice](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/vk/definitions/struct.PhysicalDevice.html "struct ash::vk::definitions::PhysicalDevice")

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2504-2506)

#### pub fn get_physical_device_features(&self) -> &[PhysicalDeviceFeatures](struct.PhysicalDeviceFeatures.html "struct wgpu_hal::vulkan::PhysicalDeviceFeatures")

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2508-2510)

#### pub fn physical_device_capabilities(&self) -> &PhysicalDeviceProperties

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2512-2514)

#### pub fn shared_instance(&self) -> &[InstanceShared](struct.InstanceShared.html "struct wgpu_hal::vulkan::InstanceShared")

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2516-2531)

#### pub fn required_device_extensions( &self, features: [Features](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/features/struct.Features.html "struct wgpu_types::features::Features"), ) -> [Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<&'static [CStr](https://doc.rust-lang.org/nightly/core/ffi/c_str/struct.CStr.html "struct core::ffi::c_str::CStr")>

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2547-2560)

#### pub fn physical_device_features( &self, enabled_extensions: &[&'static [CStr](https://doc.rust-lang.org/nightly/core/ffi/c_str/struct.CStr.html "struct core::ffi::c_str::CStr")], features: [Features](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/features/struct.Features.html "struct wgpu_types::features::Features"), ) -> [PhysicalDeviceFeatures](struct.PhysicalDeviceFeatures.html "struct wgpu_hal::vulkan::PhysicalDeviceFeatures")

Create a `PhysicalDeviceFeatures` for opening a logical device with `features` from this adapter.

The given `enabled_extensions` set must include all the extensions selected by [`required_device_extensions`](struct.Adapter.html#method.required_device_extensions "method wgpu_hal::vulkan::Adapter::required_device_extensions") when passed `features`. Otherwise, the `PhysicalDeviceFeatures` value may not be able to select all the Vulkan features needed to represent `features` and this adapter’s characteristics.

Typically, you’d simply call `required_device_extensions`, and then pass its return value and the feature set you gave it directly to this function. But it’s fine to add more extensions to the list.

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2570-2985)

#### pub unsafe fn device_from_raw( &self, raw_device: [Device](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/device/struct.Device.html "struct ash::device::Device"), drop_callback: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[DropCallback](../type.DropCallback.html "type wgpu_hal::DropCallback")>, enabled_extensions: &[&'static [CStr](https://doc.rust-lang.org/nightly/core/ffi/c_str/struct.CStr.html "struct core::ffi::c_str::CStr")], features: [Features](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/features/struct.Features.html "struct wgpu_types::features::Features"), limits: &[Limits](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/limits/struct.Limits.html "struct wgpu_types::limits::Limits"), memory_hints: &[MemoryHints](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/device/enum.MemoryHints.html "enum wgpu_types::device::MemoryHints"), family_index: [u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html), queue_index: [u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[OpenDevice](../struct.OpenDevice.html "struct wgpu_hal::OpenDevice")<[Api](struct.Api.html "struct wgpu_hal::vulkan::Api")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

##### §Safety

  * `raw_device` must be created from this adapter.
  * `raw_device` must be created using `family_index`, `enabled_extensions` and `physical_device_features()`
  * `enabled_extensions` must be a superset of `required_device_extensions()`.
  * If `drop_callback` is [`None`](https://doc.rust-lang.org/nightly/core/option/enum.Option.html#variant.None "variant core::option::Option::None"), wgpu-hal will take ownership of `raw_device`. If `drop_callback` is [`Some`](https://doc.rust-lang.org/nightly/core/option/enum.Option.html#variant.Some "variant core::option::Option::Some"), `raw_device` must be valid until the callback is called.

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2987-2989)

#### pub fn texture_format_as_raw(&self, texture_format: [TextureFormat](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/texture/format/enum.TextureFormat.html "enum wgpu_types::texture::format::TextureFormat")) -> [Format](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/vk/enums/struct.Format.html "struct ash::vk::enums::Format")

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2995-3067)

#### pub unsafe fn open_with_callback<'a>( &self, features: [Features](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/features/struct.Features.html "struct wgpu_types::features::Features"), limits: &[Limits](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/limits/struct.Limits.html "struct wgpu_types::limits::Limits"), memory_hints: &[MemoryHints](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/device/enum.MemoryHints.html "enum wgpu_types::device::MemoryHints"), callback: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<[CreateDeviceCallback](type.CreateDeviceCallback.html "type wgpu_hal::vulkan::CreateDeviceCallback")<'a>>>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[OpenDevice](../struct.OpenDevice.html "struct wgpu_hal::OpenDevice")<[Api](struct.Api.html "struct wgpu_hal::vulkan::Api")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

##### §Safety:

  * Same as `open` plus
  * The callback may not change anything that the device does not support.
  * The callback may not remove features.

## Trait Implementations§

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3070-3250)§

### impl [Adapter](../trait.Adapter.html "trait wgpu_hal::Adapter") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3071)§

#### type [A](../trait.Adapter.html#associatedtype.A) = [Api](struct.Api.html "struct wgpu_hal::vulkan::Api")

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3073-3080)§

#### unsafe fn [open](../trait.Adapter.html#tymethod.open)( &self, features: [Features](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/features/struct.Features.html "struct wgpu_types::features::Features"), limits: &[Limits](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/limits/struct.Limits.html "struct wgpu_types::limits::Limits"), memory_hints: &[MemoryHints](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/device/enum.MemoryHints.html "enum wgpu_types::device::MemoryHints"), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[OpenDevice](../struct.OpenDevice.html "struct wgpu_hal::OpenDevice")<[Api](struct.Api.html "struct wgpu_hal::vulkan::Api")>, [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3082-3199)§

#### unsafe fn [texture_format_capabilities](../trait.Adapter.html#tymethod.texture_format_capabilities)( &self, format: [TextureFormat](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/texture/format/enum.TextureFormat.html "enum wgpu_types::texture::format::TextureFormat"), ) -> [TextureFormatCapabilities](../struct.TextureFormatCapabilities.html "struct wgpu_hal::TextureFormatCapabilities")

Return the set of supported capabilities for a texture format.

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3201-3206)§

#### unsafe fn [surface_capabilities](../trait.Adapter.html#tymethod.surface_capabilities)( &self, surface: &[Surface](struct.Surface.html "struct wgpu_hal::vulkan::Surface"), ) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[SurfaceCapabilities](../struct.SurfaceCapabilities.html "struct wgpu_hal::SurfaceCapabilities")>

Returns the capabilities of working with a specified surface. [Read more](../trait.Adapter.html#tymethod.surface_capabilities)

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3208-3215)§

#### unsafe fn [surface_display_hdr_info](../trait.Adapter.html#method.surface_display_hdr_info)( &self, surface: &[Surface](struct.Surface.html "struct wgpu_hal::vulkan::Surface"), ) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[DisplayHdrInfo](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/surface/struct.DisplayHdrInfo.html "struct wgpu_types::surface::DisplayHdrInfo")>

Returns the HDR / luminance characteristics of the display backing `surface`, queried from the OS on each call. [Read more](../trait.Adapter.html#method.surface_display_hdr_info)

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3217-3237)§

#### unsafe fn [get_presentation_timestamp](../trait.Adapter.html#tymethod.get_presentation_timestamp)(&self) -> [PresentationTimestamp](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/surface/struct.PresentationTimestamp.html "struct wgpu_types::surface::PresentationTimestamp")

Creates a [`PresentationTimestamp`](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/surface/struct.PresentationTimestamp.html "struct wgpu_types::surface::PresentationTimestamp") using the adapter’s WSI.

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3239-3241)§

#### fn [get_ordered_buffer_usages](../trait.Adapter.html#tymethod.get_ordered_buffer_usages)(&self) -> [BufferUses](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/buffer/struct.BufferUses.html "struct wgpu_types::buffer::BufferUses")

The combination of all usages that the are guaranteed to be be ordered by the hardware. If a usage is ordered, then if the buffer state doesn’t change between draw calls, there are no barriers needed for synchronization.

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#3247-3249)§

#### fn [get_ordered_texture_usages](../trait.Adapter.html#tymethod.get_ordered_texture_usages)(&self) -> [TextureUses](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/texture/struct.TextureUses.html "struct wgpu_types::texture::TextureUses")

The combination of all usages that the are guaranteed to be be ordered by the hardware. If a usage is ordered, then if the buffer state doesn’t change between draw calls, there are no barriers needed for synchronization.

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#301)§

### impl [Debug](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html "trait core::fmt::Debug") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#301)§

#### fn [fmt](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html#tymethod.fmt)(&self, f: &mut [Formatter](https://doc.rust-lang.org/nightly/core/fmt/struct.Formatter.html "struct core::fmt::Formatter")<'_>) -> [Result](https://doc.rust-lang.org/nightly/core/fmt/type.Result.html "type core::fmt::Result")

Formats the value using the given formatter. [Read more](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html#tymethod.fmt)

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

### impl [DynResource](../trait.DynResource.html "trait wgpu_hal::DynResource") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

#### fn [as_any](../trait.DynResource.html#tymethod.as_any)(&self) -> &dyn [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

#### fn [as_any_mut](../trait.DynResource.html#tymethod.as_any_mut)(&mut self) -> &mut dyn [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any")

## Auto Trait Implementations§

§

### impl ![RefUnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.RefUnwindSafe.html "trait core::panic::unwind_safe::RefUnwindSafe") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

§

### impl ![UnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.UnwindSafe.html "trait core::panic::unwind_safe::UnwindSafe") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

§

### impl [Freeze](https://doc.rust-lang.org/nightly/core/marker/trait.Freeze.html "trait core::marker::Freeze") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

§

### impl [Send](https://doc.rust-lang.org/nightly/core/marker/trait.Send.html "trait core::marker::Send") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

§

### impl [Sync](https://doc.rust-lang.org/nightly/core/marker/trait.Sync.html "trait core::marker::Sync") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

§

### impl [Unpin](https://doc.rust-lang.org/nightly/core/marker/trait.Unpin.html "trait core::marker::Unpin") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

§

### impl [UnsafeUnpin](https://doc.rust-lang.org/nightly/core/marker/trait.UnsafeUnpin.html "trait core::marker::UnsafeUnpin") for [Adapter](struct.Adapter.html "struct wgpu_hal::vulkan::Adapter")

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

[Source](../../src/wgpu_hal/dynamic/adapter.rs.html#51-95)§

### impl<A> [DynAdapter](../trait.DynAdapter.html "trait wgpu_hal::DynAdapter") for A

where A: [Adapter](../trait.Adapter.html "trait wgpu_hal::Adapter") \+ [DynResource](../trait.DynResource.html "trait wgpu_hal::DynResource"),

[Source](../../src/wgpu_hal/dynamic/adapter.rs.html#52-62)§

#### unsafe fn [open](../trait.DynAdapter.html#tymethod.open)( &self, features: [Features](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/features/struct.Features.html "struct wgpu_types::features::Features"), limits: &[Limits](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/limits/struct.Limits.html "struct wgpu_types::limits::Limits"), memory_hints: &[MemoryHints](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/device/enum.MemoryHints.html "enum wgpu_types::device::MemoryHints"), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[DynOpenDevice](../struct.DynOpenDevice.html "struct wgpu_hal::DynOpenDevice"), [DeviceError](../enum.DeviceError.html "enum wgpu_hal::DeviceError")>

[Source](../../src/wgpu_hal/dynamic/adapter.rs.html#64-69)§

#### unsafe fn [texture_format_capabilities](../trait.DynAdapter.html#tymethod.texture_format_capabilities)( &self, format: [TextureFormat](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/texture/format/enum.TextureFormat.html "enum wgpu_types::texture::format::TextureFormat"), ) -> [TextureFormatCapabilities](../struct.TextureFormatCapabilities.html "struct wgpu_hal::TextureFormatCapabilities")

[Source](../../src/wgpu_hal/dynamic/adapter.rs.html#71-74)§

#### unsafe fn [surface_capabilities](../trait.DynAdapter.html#tymethod.surface_capabilities)( &self, surface: &(dyn [DynSurface](../trait.DynSurface.html "trait wgpu_hal::DynSurface") \+ 'static), ) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[SurfaceCapabilities](../struct.SurfaceCapabilities.html "struct wgpu_hal::SurfaceCapabilities")>

[Source](../../src/wgpu_hal/dynamic/adapter.rs.html#76-82)§

#### unsafe fn [surface_display_hdr_info](../trait.DynAdapter.html#tymethod.surface_display_hdr_info)( &self, surface: &(dyn [DynSurface](../trait.DynSurface.html "trait wgpu_hal::DynSurface") \+ 'static), ) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[DisplayHdrInfo](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/surface/struct.DisplayHdrInfo.html "struct wgpu_types::surface::DisplayHdrInfo")>

[Source](../../src/wgpu_hal/dynamic/adapter.rs.html#84-86)§

#### unsafe fn [get_presentation_timestamp](../trait.DynAdapter.html#tymethod.get_presentation_timestamp)(&self) -> [PresentationTimestamp](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/surface/struct.PresentationTimestamp.html "struct wgpu_types::surface::PresentationTimestamp")

[Source](../../src/wgpu_hal/dynamic/adapter.rs.html#88-90)§

#### fn [get_ordered_buffer_usages](../trait.DynAdapter.html#tymethod.get_ordered_buffer_usages)(&self) -> [BufferUses](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/buffer/struct.BufferUses.html "struct wgpu_types::buffer::BufferUses")

[Source](../../src/wgpu_hal/dynamic/adapter.rs.html#92-94)§

#### fn [get_ordered_texture_usages](../trait.DynAdapter.html#tymethod.get_ordered_texture_usages)(&self) -> [TextureUses](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/texture/struct.TextureUses.html "struct wgpu_types::texture::TextureUses")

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
