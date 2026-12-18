# Notas: wgpu 30 / wgpu-hal ↔ OpenXR (Quest / Vulkan)

Resumen de trabajo propio (2026-12-18) para acompañar la documentación descargada en
esta carpeta (`wgpu/docs/`, `wgpu/issues/10564.md`, `wgpu/issues/6142.md`) y el código
`crates/horizon-xr-gpu` + `docs/vr/INTEGRATION.md`. No es copia de código de wgpu.

## Contrato de propiedad

- OpenXR (`XR_KHR_vulkan_enable2`) crea `VkInstance`/`VkDevice` con
  `xrCreateVulkanInstanceKHR`/`xrCreateVulkanDeviceKHR`; wgpu los adopta con
  `wgpu_hal::vulkan::Instance::from_raw` → `wgpu::Instance::from_hal::<Vulkan>`,
  `expose_adapter`, `adapter.device_from_raw`, `create_adapter_from_hal` y
  `create_device_from_hal`. Todo el `unsafe` queda en `horizon-xr-gpu`.
- `wgpu::Device` es dueño del `VkDevice` (`handle_is_owned`/drop normal); hay que
  mantener vivo el `wgpu::Device` hasta después de destruir la `XrSwapchain` y sus
  imágenes. `horizon-xr-gpu::XrStereoSwapchain` guarda un clon del device declarado
  después de la swapchain (orden de drop).
- Las imágenes de la swapchain OpenXR se envuelven con
  `wgpu_hal::vulkan::Device::texture_from_raw(vk_image, ..., Some(Box::new(|| {})),
  TextureMemory::External)` y `Device::create_texture_from_hal::<Vulkan>(...,
  TextureUses::UNINITIALIZED)`. El drop callback no-op y `External` garantizan que
  wgpu nunca destruya el `VkImage` (dueño: OpenXR). `UNINITIALIZED` es correcto porque
  OpenXR entrega contenido/layout indefinido en cada `acquire`.
- `drop_guard` tiene semántica distinta entre `Instance::from_raw` y
  `texture_from_raw` (issue 6142): no asumir que un guard de instancia libera el
  `VkInstance` como el de textura libera la imagen.

## Versión Vulkan (bug real en Quest, issue 10564)

- wgpu-hal 30.0.1 usa `VkPhysicalDeviceProperties::apiVersion` (Adreno 740: 1.3) sin
  limitarlo a la versión de la instancia creada por OpenXR. Quest reporta 1.0–1.2 en
  `xrGetVulkanGraphicsRequirements2KHR`.
- Con validación, una instancia 1.1 revienta al cargar `vkGetSemaphoreCounterValue`
  (timeline semaphores 1.2) y una 1.2 falla con SPIR-V 1.6 (el límite es 1.5).
- `horizon-xr-gpu::context` selecciona la versión en la intersección
  `min(1.3, versión del loader, max del runtime)` y exige `>= max(1.1, min del
  runtime)`; rechaza rangos invertidos o insuficientes. No volver a crear la instancia
  por encima del máximo del runtime sin revisar esto.
- Se exige `Features::MULTIVIEW`, `max_multiview_view_count >= 2` real y se ajusta
  `max_buffer_size <= u32::MAX`.

## Swapchain, formato y vista por ojo

- `negotiate_vr_format` solo acepta UNORM no-sRGB (`Bgra8Unorm`/`Rgba8Unorm`, probando
  primero el preferido sin sufijo sRGB); si el runtime solo da sRGB devuelve
  `NoVrUnormFormat`. `Renderer::render_eye` exige `target.format() == frame == config`
  sin sRGB; no introducir sRGB “arreglándolo” en el renderer sin cambiar el contrato.
- `array_size >= 2` para `PRIMARY_STEREO`; `EyeTarget.view` es la vista `D2` de la capa
  del ojo (no la `D2Array` completa) para que un ojo no pise al otro. `PRIMARY_MONO`
  usa la capa 0 y ambas vistas de composición con `views[0]`.
- Si `wait_image`/`release_image` falla, la swapchain queda `Broken` y las llamadas
  posteriores devuelven `SwapchainState`; nunca llamar `xrReleaseSwapchainImage` tras un
  `xrWaitSwapchainImage` fallido (el wrapper `openxr` hace `assert!(self.waited)`).
- Antes de liberar la imagen, el callback de `run_frame` debe dejar la GPU terminada con
  el target: `render_eye` drena el hilo de submit y hace `device.poll(Wait)`. No usar
  `submit_later`/esperas diferidas para VR.

## Rendimiento / FFR

- FFR (`XR_FB_foveation*` + `VK_EXT_fragment_density_map[2]`) exige adjuntar el
  fragment density map al render pass; `wgpu-hal` no lo expone en 30.0.1. Es un spike
  (parchear `third_party/wgpu-hal` o pase Vulkan propio) y no bloquea F1/F2/F3.
  `VrConfig::foveation_level` existe (0..=3, por defecto 0) pero el render no lo aplica.
- Post-procesos/ajustes que el renderer debe mantener apagados en VR: TAA, FXAA,
  upscale, frame generation, HDR, GPU culling, shader packs y world views de mods;
  además `apply_ui_settings`, `frame_autotune` y `shader_pack_inputs` no deben
  reactivarlos.

## Enlaces locales

- `docs/vr/INTEGRATION.md` (estado del puente, riesgos del renderer y orden de glue).
- `crates/horizon-xr-gpu/README.md` (API pública y orden de integración).
- `openxr/spec/extensions/khr/khr_vulkan_enable2.adoc`,
  `openxr/spec/extensions/fb/fb_foveation*.adoc`,
  `openxr/spec/extensions/meta/meta_vulkan_swapchain_create_info.adoc`.
- `meta/os-fixed-foveated-rendering.md`, `meta/os-stereo-with-foveated-inset.md`.
