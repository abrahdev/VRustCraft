<!-- Fuente: https://docs.rs/wgpu-hal/30.0.1/wgpu_hal/vulkan/struct.Instance.html
     Descargado: 2026-12-18. HTML convertido a Markdown (solo documentación). -->

[wgpu_hal](../index.html)::[vulkan](index.html)

# Struct Instance Copy item path

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#213-215)

    pub struct Instance { /* private fields */ }

Available on **`vulkan`** only.

## Implementations§

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2218-2497)§

### impl [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

[Source](../../src/wgpu_hal/vulkan/adapter.rs.html#2219-2496)

#### pub fn expose_adapter(&self, phd: [PhysicalDevice](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/vk/definitions/struct.PhysicalDevice.html "struct ash::vk::definitions::PhysicalDevice")) -> [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[ExposedAdapter](../struct.ExposedAdapter.html "struct wgpu_hal::ExposedAdapter")<[Api](struct.Api.html "struct wgpu_hal::vulkan::Api")>>

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#193-860)§

### impl [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#194-196)

#### pub fn shared_instance(&self) -> &[InstanceShared](struct.InstanceShared.html "struct wgpu_hal::vulkan::InstanceShared")

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#227-302)

#### pub fn desired_extensions( entry: &[Entry](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/entry/struct.Entry.html "struct ash::entry::Entry"), _instance_api_version: [u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html), flags: [InstanceFlags](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/instance/struct.InstanceFlags.html "struct wgpu_types::instance::InstanceFlags"), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<&'static [CStr](https://doc.rust-lang.org/nightly/core/ffi/c_str/struct.CStr.html "struct core::ffi::c_str::CStr")>, [InstanceError](../struct.InstanceError.html "struct wgpu_hal::InstanceError")>

Return the instance extension names wgpu would like to enable.

Return a vector of the names of instance extensions actually available on `entry` that wgpu would like to enable.

The `instance_api_version` argument should be the instance’s Vulkan API version, as obtained from `vkEnumerateInstanceVersion`. This is the same space of values as the `VK_API_VERSION` constants.

Note that wgpu can function without many of these extensions (for example, `VK_KHR_wayland_surface` is certainly not going to be available everywhere), but if one of these extensions is available at all, wgpu assumes that it has been enabled.

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#317-385)

#### pub unsafe fn from_raw( entry: [Entry](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/entry/struct.Entry.html "struct ash::entry::Entry"), raw_instance: [Instance](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/instance/struct.Instance.html "struct ash::instance::Instance"), instance_api_version: [u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html), android_sdk_version: [u32](https://doc.rust-lang.org/nightly/std/primitive.u32.html), debug_utils_create_info: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[DebugUtilsCreateInfo](struct.DebugUtilsCreateInfo.html "struct wgpu_hal::vulkan::DebugUtilsCreateInfo")>, extensions: [Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<&'static [CStr](https://doc.rust-lang.org/nightly/core/ffi/c_str/struct.CStr.html "struct core::ffi::c_str::CStr")>, flags: [InstanceFlags](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/instance/struct.InstanceFlags.html "struct wgpu_types::instance::InstanceFlags"), memory_budget_thresholds: [MemoryBudgetThresholds](https://docs.rs/wgpu-types/30.0.1/x86_64-unknown-linux-gnu/wgpu_types/instance/struct.MemoryBudgetThresholds.html "struct wgpu_types::instance::MemoryBudgetThresholds"), has_nv_optimus: [bool](https://doc.rust-lang.org/nightly/std/primitive.bool.html), drop_callback: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[DropCallback](../type.DropCallback.html "type wgpu_hal::DropCallback")>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<Self, [InstanceError](../struct.InstanceError.html "struct wgpu_hal::InstanceError")>

##### §Safety

  * `raw_instance` must be created from `entry`
  * `raw_instance` must be created respecting `instance_api_version`, `extensions` and `flags`
  * `extensions` must be a superset of `desired_extensions()` and must be created from the same entry, `instance_api_version`` and flags.
  * `android_sdk_version` is ignored and can be `0` for all platforms besides Android
  * If `drop_callback` is [`None`](https://doc.rust-lang.org/nightly/core/option/enum.Option.html#variant.None "variant core::option::Option::None"), wgpu-hal will take ownership of `raw_instance`. If `drop_callback` is [`Some`](https://doc.rust-lang.org/nightly/core/option/enum.Option.html#variant.Some "variant core::option::Option::Some"), `raw_instance` must be valid until the callback is called.

If `debug_utils_user_data` is `Some`, then the validation layer is available, so create a [`vk::DebugUtilsMessengerEXT`](https://docs.rs/ash/0.38.0+1.3.281/x86_64-unknown-linux-gnu/ash/vk/definitions/struct.DebugUtilsMessengerEXT.html "struct ash::vk::definitions::DebugUtilsMessengerEXT").

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#570-859)

#### pub unsafe fn init_with_callback( desc: &[InstanceDescriptor](../struct.InstanceDescriptor.html "struct wgpu_hal::InstanceDescriptor")<'_>, callback: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<[CreateInstanceCallback](type.CreateInstanceCallback.html "type wgpu_hal::vulkan::CreateInstanceCallback")<'_>>>, ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<Self, [InstanceError](../struct.InstanceError.html "struct wgpu_hal::InstanceError")>

`Instance::init` but with a callback. If you want to add extensions, add the to the `Vec<'static CStr>` not the create info, otherwise it will be overwritten

##### §Safety:

Same as `init` but additionally

  * Callback must not remove features.
  * Callback must not change anything to what the instance does not support.

## Trait Implementations§

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#212)§

### impl [Debug](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html "trait core::fmt::Debug") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#212)§

#### fn [fmt](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html#tymethod.fmt)(&self, f: &mut [Formatter](https://doc.rust-lang.org/nightly/core/fmt/struct.Formatter.html "struct core::fmt::Formatter")<'_>) -> [Result](https://doc.rust-lang.org/nightly/core/fmt/type.Result.html "type core::fmt::Result")

Formats the value using the given formatter. [Read more](https://doc.rust-lang.org/nightly/core/fmt/trait.Debug.html#tymethod.fmt)

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

### impl [DynResource](../trait.DynResource.html "trait wgpu_hal::DynResource") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

#### fn [as_any](../trait.DynResource.html#tymethod.as_any)(&self) -> &dyn [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any")

[Source](../../src/wgpu_hal/vulkan/mod.rs.html#92-116)§

#### fn [as_any_mut](../trait.DynResource.html#tymethod.as_any_mut)(&mut self) -> &mut dyn [Any](https://doc.rust-lang.org/nightly/core/any/trait.Any.html "trait core::any::Any")

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#877-999)§

### impl [Instance](../trait.Instance.html "trait wgpu_hal::Instance") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#878)§

#### type [A](../trait.Instance.html#associatedtype.A) = [Api](struct.Api.html "struct wgpu_hal::vulkan::Api")

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#880-882)§

#### unsafe fn [init](../trait.Instance.html#tymethod.init)(desc: &[InstanceDescriptor](../struct.InstanceDescriptor.html "struct wgpu_hal::InstanceDescriptor")<'_>) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<Self, [InstanceError](../struct.InstanceError.html "struct wgpu_hal::InstanceError")>

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#884-938)§

#### unsafe fn [create_surface](../trait.Instance.html#tymethod.create_surface)( &self, display_handle: [RawDisplayHandle](https://docs.rs/raw-window-handle/0.6.2/x86_64-unknown-linux-gnu/raw_window_handle/enum.RawDisplayHandle.html "enum raw_window_handle::RawDisplayHandle"), window_handle: [RawWindowHandle](https://docs.rs/raw-window-handle/0.6.2/x86_64-unknown-linux-gnu/raw_window_handle/enum.RawWindowHandle.html "enum raw_window_handle::RawWindowHandle"), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Surface](struct.Surface.html "struct wgpu_hal::vulkan::Surface"), [InstanceError](../struct.InstanceError.html "struct wgpu_hal::InstanceError")>

[Source](../../src/wgpu_hal/vulkan/instance.rs.html#940-998)§

#### unsafe fn [enumerate_adapters](../trait.Instance.html#tymethod.enumerate_adapters)( &self, _surface_hint: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<&[Surface](struct.Surface.html "struct wgpu_hal::vulkan::Surface")>, ) -> [Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[ExposedAdapter](../struct.ExposedAdapter.html "struct wgpu_hal::ExposedAdapter")<[Api](struct.Api.html "struct wgpu_hal::vulkan::Api")>>

`surface_hint` is only used by the GLES backend targeting WebGL2

## Auto Trait Implementations§

§

### impl ![RefUnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.RefUnwindSafe.html "trait core::panic::unwind_safe::RefUnwindSafe") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

§

### impl ![UnwindSafe](https://doc.rust-lang.org/nightly/core/panic/unwind_safe/trait.UnwindSafe.html "trait core::panic::unwind_safe::UnwindSafe") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

§

### impl [Freeze](https://doc.rust-lang.org/nightly/core/marker/trait.Freeze.html "trait core::marker::Freeze") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

§

### impl [Send](https://doc.rust-lang.org/nightly/core/marker/trait.Send.html "trait core::marker::Send") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

§

### impl [Sync](https://doc.rust-lang.org/nightly/core/marker/trait.Sync.html "trait core::marker::Sync") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

§

### impl [Unpin](https://doc.rust-lang.org/nightly/core/marker/trait.Unpin.html "trait core::marker::Unpin") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

§

### impl [UnsafeUnpin](https://doc.rust-lang.org/nightly/core/marker/trait.UnsafeUnpin.html "trait core::marker::UnsafeUnpin") for [Instance](struct.Instance.html "struct wgpu_hal::vulkan::Instance")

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

[Source](../../src/wgpu_hal/dynamic/instance.rs.html#46-71)§

### impl<I> [DynInstance](../trait.DynInstance.html "trait wgpu_hal::DynInstance") for I

where I: [Instance](../trait.Instance.html "trait wgpu_hal::Instance") \+ [DynResource](../trait.DynResource.html "trait wgpu_hal::DynResource"),

[Source](../../src/wgpu_hal/dynamic/instance.rs.html#47-54)§

#### unsafe fn [create_surface](../trait.DynInstance.html#tymethod.create_surface)( &self, display_handle: [RawDisplayHandle](https://docs.rs/raw-window-handle/0.6.2/x86_64-unknown-linux-gnu/raw_window_handle/enum.RawDisplayHandle.html "enum raw_window_handle::RawDisplayHandle"), window_handle: [RawWindowHandle](https://docs.rs/raw-window-handle/0.6.2/x86_64-unknown-linux-gnu/raw_window_handle/enum.RawWindowHandle.html "enum raw_window_handle::RawWindowHandle"), ) -> [Result](https://doc.rust-lang.org/nightly/core/result/enum.Result.html "enum core::result::Result")<[Box](https://doc.rust-lang.org/nightly/alloc/boxed/struct.Box.html "struct alloc::boxed::Box")<dyn [DynSurface](../trait.DynSurface.html "trait wgpu_hal::DynSurface")>, [InstanceError](../struct.InstanceError.html "struct wgpu_hal::InstanceError")>

[Source](../../src/wgpu_hal/dynamic/instance.rs.html#56-70)§

#### unsafe fn [enumerate_adapters](../trait.DynInstance.html#tymethod.enumerate_adapters)( &self, surface_hint: [Option](https://doc.rust-lang.org/nightly/core/option/enum.Option.html "enum core::option::Option")<&(dyn [DynSurface](../trait.DynSurface.html "trait wgpu_hal::DynSurface") \+ 'static)>, ) -> [Vec](https://doc.rust-lang.org/nightly/alloc/vec/struct.Vec.html "struct alloc::vec::Vec")<[DynExposedAdapter](../struct.DynExposedAdapter.html "struct wgpu_hal::DynExposedAdapter")>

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
