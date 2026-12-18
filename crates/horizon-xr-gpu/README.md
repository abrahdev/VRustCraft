# horizon-xr-gpu

Puente `unsafe` entre OpenXR (`XR_KHR_vulkan_enable2`) y **wgpu 30.0.1** sobre
Vulkan. Aísla en un solo crate la creación del `VkInstance`/`VkDevice` a través
de OpenXR, el envoltorio de sus handles con `wgpu-hal` y el empaquetado de las
imágenes de una swapchain OpenXR como `wgpu::Texture`.

## API pública

- `context::create_wgpu_instance(&openxr::Instance, SystemId) -> Result<wgpu::Instance, XrGpuError>`
  — crea el `VkInstance` con `xrCreateVulkanInstanceKHR` usando las extensiones
  de `wgpu-hal::vulkan::Instance::desired_extensions` y lo envuelve con
  `Instance::from_raw` + `wgpu::Instance::from_hal::<Vulkan>`.
- `context::create_wgpu_device(&Instance, SystemId, &wgpu::Instance, Features, &[&'static CStr])`
  — obtiene el `VkPhysicalDevice` con `xrGetVulkanGraphicsDeviceKHR`, crea el
  `VkDevice` con `xrCreateVulkanDeviceKHR` (features requeridas + multiview),
  ajusta límites (`max_buffer_size <= u32::MAX`, `max_multiview_view_count >= 2`)
  y devuelve `(wgpu::Adapter, wgpu::Device, wgpu::Queue, DeviceHandles)`.
- `context::DeviceHandles` — copia cruda de `VkInstance`, `VkPhysicalDevice`,
  `VkDevice`, `queue_family_index`, `queue_index`; su `Drop` es no-op (el
  `VkDevice` lo destruye `wgpu-hal` al caer el `Device`).
  `session_create_info()` construye el `openxr::vulkan::SessionCreateInfo`.
- `session::XrRuntime::load(platform_info, &ApplicationInfo)` — carga el
  loader OpenXR, crea instancia/sistema HMD, elige `PRIMARY_STEREO` (o
  `PRIMARY_MONO`) y expone tamaño recomendado y blend mode. En Android exige
  `XR_KHR_android_create_instance` y usa el `AndroidPlatformInfo` del llamador.
- `session::XrRuntime::create_session(&SessionCreateInfo)` /
  `create_session_with_handles(&DeviceHandles)` — crea la sesión Vulkan y
  devuelve `XrSession` (`session`, `frame_waiter`, `frame_stream`, `view_config`,
  `blend_mode`, tamaño recomendado). `pose_from_openxr`/`fov_from_openxr`
  convierten a los tipos puros de `horizon-xr`.
- `swapchain::XrStereoSwapchain::create(&Session<Vulkan>, &wgpu::Device, width, height, format, array_size)`
  — negocia formato `VkFormat`↔wgpu, crea la swapchain OpenXR y envuelve cada
  `VkImage` con `texture_from_raw(..., TextureMemory::External)` (drop callback
  no-op: las imágenes son de OpenXR) y
  `Device::create_texture_from_hal::<Vulkan>(..., TextureUses::UNINITIALIZED)`.
  Provee `textures()`, `array_views()` (`D2Array`), `layer_views()` (`D2` por
  capa), `image_index()`, `acquire_image()`, `wait_image()`, `release_image()`
  (y los combinados `acquire()`/`release()`), además de
  `wgpu_format_to_vk`/`vk_format_to_wgpu` y `map_texture_usage_to_hal`.

## Orden de integración

```rust
let runtime = unsafe { XrRuntime::load(platform_info, &app_info) }?;
let instance = unsafe { create_wgpu_instance(&runtime.instance, runtime.system) }?;
let (adapter, device, queue, handles) = unsafe {
    create_wgpu_device(
        &runtime.instance,
        runtime.system,
        &instance,
        wanted_features, // debe incluir Features::MULTIVIEW (se exige)
        &[],
    )
}?;
let session = unsafe { runtime.create_session_with_handles(&handles) }?;
let swapchain = XrStereoSwapchain::create(
    &session.session,
    &device,
    runtime.recommended_width,
    runtime.recommended_height,
    wgpu::TextureFormat::Bgra8UnormSrgb,
    2, // 2 capas para multiview; si el runtime lo rechaza, reintentar con 1
)?;
```

## Estado

- Compila para host (`cargo check -p horizon-xr-gpu`) y
  `aarch64-linux-android` (`cargo check -p horizon-xr-gpu --target aarch64-linux-android`).
- **No probado en visor**: no se ha ejecutado en Quest ni con un runtime OpenXR
  real; falta validar en dispositivo la negociación de formato, el swapchain de
  2 capas/multiview y la presentación.
- No registra `set_device_lost_callback` (el llamador puede hacerlo sobre el
  `wgpu::Device` devuelto).
- `array_size` se respeta tal cual; un runtime que rechace 2 capas devuelve
  error y el llamador decide el fallback a 1 capa.

Ver el plan de integración F2 en `docs/vr/INTEGRATION.md` (§1 puente
OpenXR↔wgpu y §2 rutas de render estéreo).
