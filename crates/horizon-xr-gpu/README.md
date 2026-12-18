# horizon-xr-gpu

Puente `unsafe` entre OpenXR (`XR_KHR_vulkan_enable2`) y **wgpu 30.0.1** sobre
Vulkan. Aísla en un solo crate la creación del `VkInstance`/`VkDevice` a través
de OpenXR, el envoltorio de sus handles con `wgpu-hal`, las imágenes de una
swapchain OpenXR como `wgpu::Texture` y el bucle de frame (`XrFrameDriver`) que
entrega cada ojo al renderer.

## API pública

### Contexto (`context`)

- `unsafe create_wgpu_instance(&openxr::Instance, SystemId) -> Result<wgpu::Instance, XrGpuError>`
  — llama primero a `graphics_requirements::<Vulkan>`, elige la versión Vulkan
  en la intersección de la preferencia 1.3 de wgpu, el loader y el rango del
  runtime, pide las extensiones a `wgpu-hal` y crea el `VkInstance` con
  `xrCreateVulkanInstanceKHR`; lo envuelve con `Instance::from_raw` +
  `wgpu::Instance::from_hal::<Vulkan>`.
- `unsafe create_wgpu_device(&Instance, SystemId, &wgpu::Instance, Features, &[&'static CStr])`
  — obtiene el `VkPhysicalDevice` con `xrGetVulkanGraphicsDeviceKHR`, crea el
  `VkDevice` con `xrCreateVulkanDeviceKHR`, exige `Features::MULTIVIEW`, comprueba
  que el límite real `max_multiview_view_count >= 2` y ajusta
  `max_buffer_size <= u32::MAX`; devuelve
  `(wgpu::Adapter, wgpu::Device, wgpu::Queue, DeviceHandles)`.
- `context::DeviceHandles` — copia cruda de `VkInstance`, `VkPhysicalDevice`,
  `VkDevice`, `queue_family_index` y `queue_index`; su `Drop` es no-op (el
  `VkDevice` lo destruye `wgpu-hal` al caer el `Device`).
  `session_create_info()` construye `openxr::vulkan::SessionCreateInfo`.

### Sesión (`session`)

- `XrRuntime::load(platform_info, &ApplicationInfo)` — carga el loader OpenXR,
  crea instancia/sistema HMD, elige `PRIMARY_STEREO` (o `PRIMARY_MONO`) y expone
  tamaño recomendado no nulo, blend mode y extensiones disponibles. En Android
  exige `XR_KHR_android_create_instance` y usa el `AndroidPlatformInfo` del
  llamador.
- `XrRuntime::create_session(&SessionCreateInfo)` /
  `create_session_with_handles(&DeviceHandles)` — crean `XrSession` (`session`,
  `frame_waiter`, `frame_stream`, `view_config`, `blend_mode`, tamaño
  recomendado) validando el número de vistas (`PRIMARY_STEREO` = 2,
  `PRIMARY_MONO` = 1). `pose_from_openxr`/`fov_from_openxr` convierten a los tipos
  puros de `horizon-xr`.

### Swapchain (`swapchain`)

- `negotiate_vr_format(runtime_formats, preferred) -> Result<(u32, wgpu::TextureFormat), XrGpuError>`
  — negocia solo formatos UNORM no-sRGB (`Bgra8Unorm` o `Rgba8Unorm`): quita el
  sufijo sRGB a `preferred` y prueba preferido → `Bgra8Unorm` → `Rgba8Unorm`. Si
  el runtime solo ofrece sRGB o formatos desconocidos devuelve
  `XrGpuError::NoVrUnormFormat`.
- `XrStereoSwapchain::create_vr(&Session<Vulkan>, &wgpu::Device, width, height, preferred_format, array_size)`
  — crea la swapchain con el formato negociado por `negotiate_vr_format`.
  `array_size` se pide tal cual (`>= 2` para `PRIMARY_STEREO`, 1 para
  `PRIMARY_MONO`); rechaza geometría nula y formatos cuyos features/usos no
  soporta el device. `XrStereoSwapchain::create` sigue existiendo como constructor
  genérico que acepta cualquier formato conocido.
- Cada `VkImage` se envuelve una vez con
  `texture_from_raw(..., TextureMemory::External)` (drop callback no-op: las
  imágenes son de OpenXR) y `Device::create_texture_from_hal::<Vulkan>`; la
  swapchain guarda un clon del `wgpu::Device` para que el `VkDevice` viva hasta
  después de destruir la swapchain OpenXR. Expone `textures()`, `array_views()`
  (`D2Array`), `layer_views()` (`D2` por capa, orden imagen→capa),
  `texture()/array_view()/layer_view(index[, layer])`, `image_index()`,
  `is_usable()`, `acquire_image()`/`wait_image(timeout)`/`release_image()` (y los
  combinados `acquire()`/`release()`), además de `format`, `width`, `height`,
  `array_size`, `image_count` y
  `wgpu_format_to_vk`/`vk_format_to_wgpu`/`map_texture_usage_to_hal`. Un fallo de
  `wait_image` o `release_image` marca la swapchain como no usable
  (`XrGpuError::SwapchainState`) hasta que el llamador la recree.

### Driver de frame (`driver`)

- `XrFrameDriver::new(&XrRuntime, XrSession, XrStereoSwapchain)` — crea el espacio
  `STAGE` con fallback a `LOCAL` (`space_is_local_fallback()`), valida la
  configuración de vistas y exige `array_size >= 2` para `PRIMARY_STEREO` (capas
  0 y 1) o 1 capa para `PRIMARY_MONO`.
- `XrFrameDriver::run_frame(draw_eye)` — el callback es
  `FnMut(&EyeFrame, &EyeTarget<'_>) -> Result<(), String>`. Sondea los eventos de
  sesión/instancia (`READY`→begin, `STOPPING`→end, `EXITING`/`LOSS_PENDING`→
  `FrameOutcome::Exit`), conduce `wait_frame`/`begin_frame`, valida los flags de
  `locate_views`, adquiere/espera la imagen de la swapchain, llama al callback una
  vez por vista y libera la imagen y envía `CompositionLayerProjection`
  (`FrameOutcome::Rendered`). Si no hay foco/tracking válido o no toca renderizar
  cierra el frame con capas vacías y devuelve `FrameOutcome::Skipped`. Si el
  callback falla, libera la imagen y cierra con capas vacías devolviendo
  `XrGpuError::EyeDraw`; si falla `wait_image`/`release_image`, marca la swapchain
  rota y siempre cierra el frame.
- `EyeFrame { index, pose, fov, pose_xr, fov_xr }` y
  `EyeTarget { image_index, layer, texture, view }`: `view` es la vista `D2` de
  la capa de ese ojo y `texture` la textura `wgpu` completa de la imagen de la
  swapchain.
- `starling_eye_matrices(pose, fov, near, far)` — devuelve `(view, projection)`
  (`horizon_xr::math::eye_view` + `asymmetric_projection` asimétrica reverse-Z)
  para `Renderer::render_eye`; el llamador debe componer la pose `stage_from_eye`
  con `world_from_stage` (ver la documentación de la función).

## Orden de integración

```rust
let runtime = unsafe { XrRuntime::load(platform_info, &app_info) }?;
let instance = unsafe { create_wgpu_instance(&runtime.instance, runtime.system) }?;
let (adapter, device, queue, handles) = unsafe {
    create_wgpu_device(
        &runtime.instance,
        runtime.system,
        &instance,
        wanted_features, // Features::MULTIVIEW se exige siempre
        &[],
    )
}?;
let session = unsafe { runtime.create_session_with_handles(&handles) }?;
let swapchain = XrStereoSwapchain::create_vr(
    &session.session,
    &device,
    runtime.recommended_width,
    runtime.recommended_height,
    wgpu::TextureFormat::Bgra8Unorm,
    2, // 2 capas para multiview/PRIMARY_STEREO; 1 para PRIMARY_MONO
)?;
// Pasar `swapchain.format` al `VrGpuInit::format` del renderer (UNORM no-sRGB),
// junto con las dimensiones `runtime.recommended_width`/`height`.
let mut driver = XrFrameDriver::new(&runtime, session, swapchain)?;
driver.run_frame(|eye, target| {
    // starling_eye_matrices(eye.pose, eye.fov, near, far) -> View;
    // renderer.render_eye(&frame, target.texture, view)
    Ok(())
})?;
```

## Estado

- Compila para host (`cargo check -p horizon-xr-gpu`) y
  `aarch64-linux-android` (`cargo check -p horizon-xr-gpu --target aarch64-linux-android`);
  19 tests unitarios; `cargo fmt --check` y clippy OK.
- **No probado en visor**: no se ha ejecutado en Quest ni con un runtime OpenXR
  real; falta validar en dispositivo la negociación de formato UNORM, el
  swapchain de 2 capas/multiview, el driver y la presentación.
- No registra `set_device_lost_callback` (el llamador puede hacerlo sobre el
  `wgpu::Device` devuelto).
- `array_size` se respeta tal cual; un runtime que rechace 2 capas devuelve error y
  `PRIMARY_MONO` usa 1 capa. La costura del renderer (`VrGpuInit` +
  `Renderer::render_eye`) está implementada y falta el pegamento en
  `horizon-client` para Minecraft jugable en VR.

Ver el estado y el plan de integración F2 en `docs/vr/INTEGRATION.md` (§1 puente
OpenXR↔wgpu y §2 rutas de render estéreo).
