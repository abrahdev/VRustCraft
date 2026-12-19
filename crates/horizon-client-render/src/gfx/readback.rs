//! Screenshots of a swapchain that cannot be copied from. OpenGL's surfaces
//! offer `RENDER_ATTACHMENT` only, so a frame whose pixels are read back
//! (the screenshot key, a world's icon) is drawn into a texture that can be,
//! then drawn onto the swapchain image as a fullscreen triangle. A 16-bit frame
//! (`Renderer::frame_format`) with HDR output off goes the same way every frame.

/// The texture a frame to read back is drawn into, and the pass that puts it
/// on the swapchain afterwards.
#[derive(Default)]
pub struct Readback {
    texture: Option<wgpu::Texture>,
    /// The 8-bit texture `finish` put the frame on, where the swapchain image can't be read
    /// back; `present` then draws it instead of `texture`.
    finished: Option<wgpu::Texture>,
    blitter: Option<(wgpu::TextureFormat, wgpu::util::TextureBlitter)>,
    /// A frame drew into `texture` (or `finished`) and still has to reach the swapchain.
    drawn: bool,
}

impl Readback {
    /// The texture this frame draws into instead of the swapchain image
    /// `surface`, in the frame's `format`: `None` unless that differs from the
    /// swapchain's, or the frame is read back (`screenshot`) and the image
    /// cannot be copied from.
    ///
    /// `layered_target` says `surface` is a multi-layer VR eye image the frame draws
    /// through one single-layer view: a screenshot then always gets its own 2D texture
    /// so the current eye layer is read back (not layer 0 of the whole array) and can
    /// be drawn onto that layer view afterwards.
    pub fn target(
        &mut self,
        device: &wgpu::Device,
        surface: &wgpu::Texture,
        format: wgpu::TextureFormat,
        screenshot: bool,
        layered_target: bool,
    ) -> Option<wgpu::Texture> {
        if format == surface.format().remove_srgb_suffix()
            && (!screenshot
                || (!layered_target && surface.usage().contains(wgpu::TextureUsages::COPY_SRC)))
        {
            return None;
        }
        // One 2D layer even when `surface` is a multi-layer VR eye image: the frame's own
        // passes, `copy_frame` and the single-layer `present_to_view` blit all target 2D.
        let size = wgpu::Extent3d {
            depth_or_array_layers: 1,
            ..surface.size()
        };
        if self
            .texture
            .as_ref()
            .is_none_or(|t| t.size() != size || t.format() != format)
        {
            self.texture = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Horizon screenshot frame"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }));
        }
        self.drawn = true;
        self.texture.clone()
    }

    /// The frame `target` gave, finished onto 8 bits of the swapchain image `surface`'s format,
    /// clipped and rounded as an 8-bit frame holds it, for what draws over it from here on
    /// (`Renderer::overlay_format`): `surface` itself, or, for a screenshot it can't be copied
    /// from, a texture of its own that `present` then draws there.
    ///
    /// `layered_target` says `surface` is a VR eye image drawn through one single-layer view:
    /// finishing always goes through a single-layer 2D texture of its own (never a default
    /// `D2Array` view of `surface`) that `present_to_view` then draws onto the eye's layer view.
    pub fn finish(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        surface: &wgpu::Texture,
        screenshot: bool,
        layered_target: bool,
    ) -> Option<wgpu::Texture> {
        let frame = self.texture.clone().filter(|_| self.drawn)?;
        let format = surface.format().remove_srgb_suffix();
        let target = if !layered_target
            && (!screenshot || surface.usage().contains(wgpu::TextureUsages::COPY_SRC))
        {
            self.drawn = false;
            surface.clone()
        } else {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Horizon finished frame"),
                size: frame.size(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            self.finished = Some(texture.clone());
            texture
        };
        let view = target.create_view(&wgpu::TextureViewDescriptor {
            format: Some(format),
            ..Default::default()
        });
        self.blit(device, encoder, &frame, &view, format);
        Some(target)
    }

    /// Abandons a frame `target` marked drawn if its passes fail before `present`: a later
    /// frame drawing straight into the destination must not get this stale texture blitted
    /// over it.
    pub fn abandon(&mut self) {
        self.drawn = false;
        self.finished = None;
    }

    #[cfg(test)]
    pub(super) fn has_pending_frame(&self) -> bool {
        self.drawn || self.finished.is_some()
    }

    /// Draws the frame `target` (or `finish`) gave onto the swapchain image `surface`; nothing
    /// when this frame drew straight into it.
    pub fn present(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        surface: &wgpu::Texture,
    ) {
        if !self.drawn {
            return;
        }
        let format = surface.format().remove_srgb_suffix();
        let target = surface.create_view(&wgpu::TextureViewDescriptor {
            format: Some(format),
            ..Default::default()
        });
        self.present_to_view(device, encoder, &target, format);
    }

    /// Draws the frame `target` (or `finish`) gave onto a specific view `target` in `format`
    /// (for a VR eye target, its single-layer `D2` eye view); nothing when this frame drew
    /// straight into the destination.
    pub fn present_to_view(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) {
        if !std::mem::take(&mut self.drawn) {
            return;
        }
        let finished = self.finished.take();
        let Some(texture) = finished.or_else(|| self.texture.clone()) else {
            return;
        };
        self.blit(device, encoder, &texture, target, format);
    }

    /// Draws `frame` onto the swapchain image (or offscreen target) `surface`.
    pub fn draw_onto(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::Texture,
        surface: &wgpu::Texture,
    ) {
        // The frame's passes write the swapchain through its non-sRGB view
        // (`view_formats`), so the copy goes there unconverted too.
        let format = surface.format().remove_srgb_suffix();
        let target = surface.create_view(&wgpu::TextureViewDescriptor {
            format: Some(format),
            ..Default::default()
        });
        self.blit(device, encoder, frame, &target, format);
    }

    /// `frame` (a 16-bit frame) in an 8-bit texture of `format`, clamped to 0..1
    /// as an 8-bit frame holds it, for a screenshot to read back.
    pub fn unorm_copy(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::Texture,
        format: wgpu::TextureFormat,
    ) -> wgpu::Texture {
        let copy = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Horizon screenshot copy"),
            size: frame.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target = copy.create_view(&Default::default());
        self.blit(device, encoder, frame, &target, format);
        copy
    }

    fn blit(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
    ) {
        if self.blitter.as_ref().is_none_or(|b| b.0 != format) {
            self.blitter = Some((format, wgpu::util::TextureBlitter::new(device, format)));
        }
        let source = source.create_view(&Default::default());
        if let Some((_, blitter)) = &self.blitter {
            blitter.copy(device, encoder, &source, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

    fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = crate::gfx::test_gpu::instance();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        pollster::block_on(adapter.request_device(&Default::default())).ok()
    }

    fn texture(device: &wgpu::Device, usage: wgpu::TextureUsages) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 70,
                height: 3,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: F,
            usage,
            view_formats: &[],
        })
    }

    fn clear(encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture, color: wgpu::Color) {
        let view = texture.create_view(&Default::default());
        clear_view(encoder, &view, color);
    }

    fn clear_view(
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        color: wgpu::Color,
    ) {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(color),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }

    fn read(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
        buffer.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        buffer.get_mapped_range(..).unwrap().to_vec()
    }

    /// The last pixel of the last row of a 70x3 frame read back by `copy_frame`.
    fn last_pixel(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
        let pixels = read(device, buffer);
        let row = 70usize * 4;
        let last = row.next_multiple_of(256) * 2 + row - 4;
        pixels[last..last + 4].to_vec()
    }

    fn layer_last_pixel(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        layer: u32,
    ) -> Vec<u8> {
        let row = crate::gfx::padded_row(70) as usize;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("layer readback"),
            size: (row * 3) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: layer,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row as u32),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: 70,
                height: 3,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        last_pixel(device, &buffer)
    }

    /// The renderer's screenshot path on a surface like OpenGL's (#3510): the
    /// frame is drawn into `target`, read back with `copy_frame` and drawn on
    /// the swapchain, with no validation error (the copy used to need the
    /// swapchain's missing `COPY_SRC`), and the swapchain shows the frame.
    #[test]
    #[ignore = "daily"]
    fn screenshot_of_a_surface_without_copy_src() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((device, queue)) = device() else {
            return;
        };
        // Sampled only so the test can look at what reached it.
        let surface = texture(
            &device,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let check = texture(
            &device,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let blitter = wgpu::util::TextureBlitter::new(&device, F);
        let mut readback = Readback::default();
        let colors = [
            (1.0, [0, 0, 255, 255]),
            // A second screenshot reuses the texture.
            (0.0, [255, 0, 0, 255]),
        ];
        for (r, bgra) in colors {
            let color = wgpu::Color {
                r,
                g: 0.0,
                b: 1.0 - r,
                a: 1.0,
            };
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let mut encoder = device.create_command_encoder(&Default::default());
            let frame = readback
                .target(&device, &surface, F, true, false)
                .unwrap_or_else(|| surface.clone());
            clear(&mut encoder, &frame, color);
            let buffer = crate::gfx::copy_frame(&device, &mut encoder, &frame, [70, 3]);
            readback.present(&device, &mut encoder, &surface);
            queue.submit([encoder.finish()]);
            if let Some(error) = pollster::block_on(scope.pop()) {
                panic!("{error}");
            }
            assert_eq!(last_pixel(&device, &buffer), bgra);
            let mut encoder = device.create_command_encoder(&Default::default());
            let view = |t: &wgpu::Texture| t.create_view(&Default::default());
            blitter.copy(&device, &mut encoder, &view(&surface), &view(&check));
            let buffer = crate::gfx::copy_frame(&device, &mut encoder, &check, [70, 3]);
            queue.submit([encoder.finish()]);
            assert_eq!(last_pixel(&device, &buffer), bgra);
        }
        assert!(!readback.drawn);
    }

    /// A surface that can be copied from, or a frame nobody reads back,
    /// draws straight into the swapchain image.
    #[test]
    #[ignore = "daily"]
    fn frames_draw_straight_to_a_readable_surface() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((device, _)) = device() else {
            return;
        };
        let mut readback = Readback::default();
        let readable = texture(
            &device,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        assert!(
            readback
                .target(&device, &readable, F, true, false)
                .is_none()
        );
        let surface = texture(&device, wgpu::TextureUsages::RENDER_ATTACHMENT);
        assert!(
            readback
                .target(&device, &surface, F, false, false)
                .is_none()
        );
        assert!(readback.texture.is_none() && !readback.drawn);
    }

    /// A 16-bit frame with HDR output off draws into a 16-bit texture of its own, and both
    /// the swapchain and a screenshot's 8-bit copy get it clamped as an 8-bit frame holds it.
    fn reaches_an_8_bit_swapchain(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        color: wgpu::Color,
        expected: [u8; 4],
    ) {
        let surface = texture(
            device,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let mut readback = Readback::default();
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = device.create_command_encoder(&Default::default());
        let frame = readback
            .target(device, &surface, format, false, false)
            .unwrap();
        assert_eq!(frame.format(), format);
        clear(&mut encoder, &frame, color);
        let copy = readback.unorm_copy(device, &mut encoder, &frame, F);
        let screenshot = crate::gfx::copy_frame(device, &mut encoder, &copy, [70, 3]);
        readback.present(device, &mut encoder, &surface);
        let presented = crate::gfx::copy_frame(device, &mut encoder, &surface, [70, 3]);
        queue.submit([encoder.finish()]);
        if let Some(error) = pollster::block_on(scope.pop()) {
            panic!("{error}");
        }
        assert_eq!(last_pixel(device, &screenshot), expected);
        assert_eq!(last_pixel(device, &presented), expected);
    }

    /// `Rgba16Unorm`, the frame HDR output draws into where the device can
    /// (`Renderer::frame_format`).
    #[test]
    #[ignore = "daily"]
    fn a_16_bit_unorm_frame_reaches_an_8_bit_swapchain() {
        let _gpu = crate::gfx::test_gpu::lock();
        let instance = crate::gfx::test_gpu::instance();
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        let wide = wgpu::Features::TEXTURE_FORMAT_16BIT_NORM
            | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
        if !adapter.features().contains(wide) {
            return;
        }
        let descriptor = wgpu::DeviceDescriptor {
            required_features: wide,
            ..Default::default()
        };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&descriptor)) else {
            return;
        };
        let color = wgpu::Color {
            r: 1.0,
            g: 0.2,
            b: 0.0,
            a: 1.0,
        };
        let unorm = wgpu::TextureFormat::Rgba16Unorm;
        reaches_an_8_bit_swapchain(&device, &queue, unorm, color, [0, 51, 255, 255]);
    }

    /// `Rgba16Float`, the frame of a shader API 0.2 pack, or of HDR on without a pack, under
    /// `HORIZON_HDR_FRAME=float` (`Renderer::frame_format`): what is left over 1 is clipped on
    /// the way.
    #[test]
    #[ignore = "daily"]
    fn a_float_frame_reaches_an_8_bit_swapchain() {
        let _gpu = crate::gfx::test_gpu::lock();
        let instance = crate::gfx::test_gpu::instance();
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        let Ok((device, queue)) = pollster::block_on(adapter.request_device(&Default::default()))
        else {
            return;
        };
        let color = wgpu::Color {
            r: 1.5,
            g: 0.2,
            b: -0.5,
            a: 1.0,
        };
        let float = wgpu::TextureFormat::Rgba16Float;
        reaches_an_8_bit_swapchain(&device, &queue, float, color, [0, 51, 255, 255]);
    }

    /// `finish` puts a float frame on 8 bits before the overlays draw: on the swapchain image
    /// itself, which `present` then leaves alone, or, for a screenshot of an image that can't
    /// be copied from, on a texture of its own that the screenshot reads and `present` draws.
    #[test]
    #[ignore = "daily"]
    fn a_float_frame_finishes_on_8_bits_before_the_overlays() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((device, queue)) = device() else {
            return;
        };
        let float = wgpu::TextureFormat::Rgba16Float;
        let color = wgpu::Color {
            r: 1.5,
            g: 0.2,
            b: -0.5,
            a: 1.0,
        };
        let check = texture(
            &device,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        );
        let blitter = wgpu::util::TextureBlitter::new(&device, F);
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        for (usage, screenshot) in [
            (wgpu::TextureUsages::COPY_SRC, false),
            (wgpu::TextureUsages::COPY_SRC, true),
            (wgpu::TextureUsages::empty(), false),
            (wgpu::TextureUsages::empty(), true),
        ] {
            let surface = texture(
                &device,
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | usage,
            );
            let mut readback = Readback::default();
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let mut encoder = device.create_command_encoder(&Default::default());
            let frame = readback
                .target(&device, &surface, float, screenshot, false)
                .unwrap();
            clear(&mut encoder, &frame, color);
            let finished = readback
                .finish(&device, &mut encoder, &surface, screenshot, false)
                .unwrap();
            assert_eq!(finished.format(), F);
            let own = screenshot && usage.is_empty();
            assert_eq!(finished == surface, !own, "{usage:?} {screenshot}");
            assert_eq!(readback.drawn, own);
            let shot = screenshot
                .then(|| crate::gfx::copy_frame(&device, &mut encoder, &finished, [70, 3]));
            readback.present(&device, &mut encoder, &surface);
            blitter.copy(&device, &mut encoder, &view(&surface), &view(&check));
            let shown = crate::gfx::copy_frame(&device, &mut encoder, &check, [70, 3]);
            queue.submit([encoder.finish()]);
            if let Some(error) = pollster::block_on(scope.pop()) {
                panic!("{usage:?} {screenshot}: {error}");
            }
            assert_eq!(last_pixel(&device, &shown), [0, 51, 255, 255]);
            if let Some(shot) = shot {
                assert_eq!(last_pixel(&device, &shot), [0, 51, 255, 255]);
            }
            assert!(!readback.drawn && readback.finished.is_none());
        }
    }

    /// A layered VR eye target always finishes on its own single-layer 2D texture (never a
    /// default `D2Array` view of `surface`), and `present_to_view` puts that frame on the
    /// chosen eye layer only.
    #[test]
    #[ignore = "daily"]
    fn a_layered_eye_target_finishes_on_a_2d_frame_and_presents_to_its_layer() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((device, queue)) = device() else {
            return;
        };
        let frame_format = wgpu::TextureFormat::Rgba16Float;
        let color = wgpu::Color {
            r: 1.5,
            g: 0.2,
            b: -0.5,
            a: 1.0,
        };
        let marker_color = wgpu::Color {
            r: 1.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        };
        for (usage, screenshot) in [
            (
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                false,
            ),
            (
                wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                true,
            ),
            (
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                false,
            ),
            (
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                true,
            ),
        ] {
            let surface = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("layered eye target"),
                size: wgpu::Extent3d {
                    width: 70,
                    height: 3,
                    depth_or_array_layers: 2,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: F,
                usage,
                view_formats: &[],
            });
            let layer_view = |layer: u32| {
                surface.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            };
            let (left, right) = (layer_view(0), layer_view(1));
            let mut readback = Readback::default();
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let mut encoder = device.create_command_encoder(&Default::default());
            let frame = readback
                .target(&device, &surface, frame_format, screenshot, true)
                .unwrap();
            assert_eq!(frame.depth_or_array_layers(), 1);
            clear_view(&mut encoder, &left, marker_color);
            clear_view(&mut encoder, &right, marker_color);
            clear(&mut encoder, &frame, color);
            let finished = readback
                .finish(&device, &mut encoder, &surface, screenshot, true)
                .unwrap();
            assert_eq!(finished.format(), F);
            assert_eq!(
                finished.size(),
                wgpu::Extent3d {
                    width: 70,
                    height: 3,
                    depth_or_array_layers: 1,
                }
            );
            assert_ne!(finished, surface);
            assert!(readback.drawn && readback.finished.is_some());
            readback.present_to_view(&device, &mut encoder, &left, F);
            queue.submit([encoder.finish()]);
            if let Some(error) = pollster::block_on(scope.pop()) {
                panic!("{usage:?} {screenshot}: {error}");
            }
            if usage.contains(wgpu::TextureUsages::COPY_SRC) {
                assert_eq!(
                    layer_last_pixel(&device, &queue, &surface, 0),
                    [0, 51, 255, 255]
                );
                assert_eq!(
                    layer_last_pixel(&device, &queue, &surface, 1),
                    [255, 0, 255, 255]
                );
            } else {
                let mut encoder = device.create_command_encoder(&Default::default());
                let buffer = crate::gfx::copy_frame(&device, &mut encoder, &finished, [70, 3]);
                queue.submit([encoder.finish()]);
                assert_eq!(last_pixel(&device, &buffer), [0, 51, 255, 255]);
            }
            assert!(!readback.has_pending_frame());
        }
    }

    /// A screenshot readback abandoned after its frame failed is not presented over a
    /// later frame that draws straight into the layer.
    #[test]
    #[ignore = "daily"]
    fn an_abandoned_screenshot_is_not_presented_to_a_later_frame() {
        let _gpu = crate::gfx::test_gpu::lock();
        let Some((device, queue)) = device() else {
            return;
        };
        let surface = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("layered eye target"),
            size: wgpu::Extent3d {
                width: 70,
                height: 3,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: F,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let layer_view = |layer: u32| {
            surface.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        let (left, right) = (layer_view(0), layer_view(1));
        let mut readback = Readback::default();
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = device.create_command_encoder(&Default::default());
        let marker = wgpu::Color {
            r: 1.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        };
        let fresh = wgpu::Color {
            r: 0.0,
            g: 1.0,
            b: 0.0,
            a: 1.0,
        };
        clear_view(&mut encoder, &left, marker);
        clear_view(&mut encoder, &right, marker);
        // A screenshot frame starts: `target` marks its 2D readback texture drawn.
        let frame = readback.target(&device, &surface, F, true, true).unwrap();
        assert_eq!(frame.depth_or_array_layers(), 1);
        assert!(readback.has_pending_frame());
        // The frame fails before drawing: abandon it.
        readback.abandon();
        assert!(!readback.has_pending_frame());
        // The next frame draws straight into the right layer: `target` returns None and
        // `present_to_view` has nothing stale to blit over the fresh pixels.
        let direct = readback.target(&device, &surface, F, false, true);
        assert!(direct.is_none());
        clear_view(&mut encoder, &right, fresh);
        readback.present_to_view(&device, &mut encoder, &right, F);
        queue.submit([encoder.finish()]);
        if let Some(error) = pollster::block_on(scope.pop()) {
            panic!("{error}");
        }
        assert_eq!(
            layer_last_pixel(&device, &queue, &surface, 0),
            [255, 0, 255, 255]
        );
        assert_eq!(
            layer_last_pixel(&device, &queue, &surface, 1),
            [0, 255, 0, 255]
        );
    }
}
