//! Vanilla 26.3's CubeMapTexture and CubeMap, separate from the pixel-filtered GUI atlas.
use crate::{Result, hud::decode_bytes};
use glam::Mat4;
use horizon_assets::resource_source::ResourceSource;
use std::sync::{Arc, Mutex};
use wgpu::util::DeviceExt;

/// Native cube order: +X, -X, +Y, -Y, +Z, -Z (CubeMapTexture.SUFFIXES).
const FACE_ORDER: [u8; 6] = [1, 3, 5, 4, 0, 2];
/// Where the cube's faces live in a resource root.
const BACKGROUND: &str = "assets/minecraft/textures/gui/title/background";

/// The title screen's six faces. The cube is on the GPU only while the title
/// screen shows, and its texels are decoded from the faces' files each time it
/// is made: kept decoded, they held 24 MiB through the whole game.
#[derive(Debug)]
pub struct Faces {
    pub size: u32,
    /// The faces' PNG files in cube order; none for a one-colour cube.
    files: Vec<Vec<u8>>,
    /// The texel of a one-colour cube.
    colour: [u8; 4],
    /// The texels decoded while loading, which the first cube takes.
    decoded: Mutex<Option<Vec<u8>>>,
}

impl Faces {
    /// The title artwork of `root` (the active resource source) over `defaults` (the
    /// game's own resources). `CubeMapTexture` registers each face with the
    /// resource manager, which takes the topmost pack that has it: a pack that
    /// leaves a face alone keeps vanilla's, and only a cube no layer completes
    /// falls back to the grey placeholder that an installation without the
    /// imported panorama shows.
    pub fn load(root: &ResourceSource, defaults: &ResourceSource) -> Self {
        Self::try_load(root, defaults).unwrap_or_else(|error| {
            log::warn!(
                "Horizon: no title panorama ({error}); drawing the built-in fallback landscape \
                 (run horizon-prepare panorama to restore the vanilla panorama)"
            );
            Self::environment_fallback(128)
        })
    }

    /// A built-in, procedural outdoor environment used when the vanilla title panorama is
    /// missing from the prepared resources: blue sky, clouds, sun, green hills and ground, so
    /// the VR title/loading screen always has an environment around the menu instead of a
    /// flat grey placeholder. No game assets are involved; it is generated in code.
    pub fn environment_fallback(size: u32) -> Self {
        let size = size.clamp(16, 512);
        let s = size as usize;
        let n = size as f32;
        let mut texels = Vec::with_capacity(s * s * 4 * 6);
        let sky_top = [0.24f32, 0.45, 0.78];
        let sky_mid = [0.53, 0.72, 0.90];
        let horizon = [0.82, 0.86, 0.84];
        let ground = [0.34, 0.46, 0.24];
        let hill_far = [0.32, 0.44, 0.40];
        let hill_near = [0.24, 0.36, 0.20];
        let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] {
            let t = t.clamp(0.0, 1.0);
            [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]
        };
        // Cube layer order is +X, -X, +Y, -Y, +Z, -Z.
        for layer in 0..6 {
            let mut rows: Vec<[u8; 4]> = Vec::with_capacity(s * s);
            for y in 0..s {
                // Work in top-to-bottom rows so the image reads naturally, then store flipped
                // like CubeMapTexture's flipY copy below.
                let v = (y as f32 + 0.5) / n;
                for x in 0..s {
                    let u = (x as f32 + 0.5) / n;
                    let rgb = match layer {
                        // Top face: zenith sky with a few soft cloud bands.
                        2 => {
                            let cloud = ((u * 9.0).sin() * (v * 7.0).cos() * 0.5
                                + (u * 17.0 + v * 5.0).sin() * 0.25)
                                .max(0.0);
                            mix(sky_top, [0.86, 0.91, 0.96], cloud * 0.55)
                        }
                        // Bottom face: earth.
                        3 => mix(
                            ground,
                            [0.25, 0.33, 0.18],
                            ((u * 11.0).sin() * (v * 13.0).cos()).abs(),
                        ),
                        _ => {
                            // Side faces: sky gradient, horizon glow, two hill ridges and the sun.
                            let (a, b) = ((u * std::f32::consts::TAU), (v * std::f32::consts::TAU));
                            let ridge = 0.62
                                + 0.035 * (a * 2.0 + layer as f32 * 0.9).sin()
                                + 0.018 * (a * 5.0 + 1.3).cos();
                            let near = 0.72
                                + 0.030 * (a * 3.0 + 2.1 + layer as f32 * 0.4).sin()
                                + 0.014 * (a * 7.0).cos();
                            let mut c = if v < ridge {
                                let t = (v / ridge).clamp(0.0, 1.0);
                                if t < 0.72 {
                                    mix(sky_top, sky_mid, t / 0.72)
                                } else {
                                    mix(sky_mid, horizon, (t - 0.72) / 0.28)
                                }
                            } else if v < near {
                                mix(hill_far, hill_near, (v - ridge) / (near - ridge))
                            } else {
                                let t = ((v - near) / (1.0 - near)).clamp(0.0, 1.0);
                                mix(hill_near, ground, t)
                            };
                            if v < ridge {
                                let cloud = ((a * 4.0 + b * 1.2 + layer as f32).sin()
                                    * (b * 2.2 + 0.7).cos())
                                .max(0.0);
                                c = mix(c, [0.93, 0.95, 0.97], cloud * 0.38);
                                // Sun on the -Z side (the direction the game faces at yaw 0).
                                if layer == 5 {
                                    let dx = u - 0.62;
                                    let dy = (v - 0.26) * 0.75;
                                    let d = (dx * dx + dy * dy).sqrt();
                                    let sun = (1.0 - d / 0.085).clamp(0.0, 1.0);
                                    c = mix(c, [1.0, 0.94, 0.72], sun.sqrt());
                                }
                            }
                            c
                        }
                    };
                    rows.push([
                        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                        255,
                    ]);
                }
            }
            for row in rows.chunks(s).rev() {
                for p in row {
                    texels.extend_from_slice(p);
                }
            }
        }
        Self {
            size,
            files: Vec::new(),
            colour: [0; 4],
            decoded: Mutex::new(Some(texels)),
        }
    }

    /// A one-texel cube of one colour.
    pub fn colour(colour: [u8; 4]) -> Self {
        Self {
            size: 1,
            files: Vec::new(),
            colour,
            decoded: Mutex::new(None),
        }
    }

    fn try_load(root: &ResourceSource, defaults: &ResourceSource) -> Result<Self> {
        let mut size = 0;
        let mut files = Vec::with_capacity(FACE_ORDER.len());
        let mut texels = Vec::new();
        for face in FACE_ORDER {
            let (path, file, (w, h, data)) = load_face(root, defaults, face)?;
            if w != h || (size != 0 && w != size) {
                return Err(
                    format!("{}: panorama faces must be equally sized squares", path).into(),
                );
            }
            size = w;
            // CubeMapTexture copies each original image with flipY=true. Keep every texel.
            for row in data.chunks_exact((w * 4) as usize).rev() {
                texels.extend_from_slice(row);
            }
            files.push(file);
        }
        // Decoded once here to check them, and kept for the first cube.
        Ok(Self {
            size,
            files,
            colour: [0; 4],
            decoded: Mutex::new(Some(texels)),
        })
    }

    /// The cube's texels, layer after layer.
    pub fn texels(&self) -> Vec<u8> {
        let loaded = self
            .decoded
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if self.files.is_empty() {
            return loaded.unwrap_or_else(|| self.colour.repeat(6));
        }
        loaded
            .or_else(|| decode_faces(&self.files).ok().map(|(_, texels)| texels))
            .unwrap_or_else(|| vec![0; (self.size * self.size * 4 * 6) as usize])
    }
}

/// The faces' files decoded, side by side, into one array of six layers of
/// equal squares.
fn decode_faces(files: &[Vec<u8>]) -> Result<(u32, Vec<u8>)> {
    let decoded: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = files
            .iter()
            .map(|file| scope.spawn(|| decode_bytes(file).map_err(|e| e.to_string())))
            .collect();
        threads
            .into_iter()
            .map(|t| t.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    });
    let mut size = 0;
    let mut texels = Vec::new();
    for (face, image) in FACE_ORDER.iter().zip(decoded) {
        let (w, h, data) = image?;
        if w != h || (size != 0 && w != size) {
            return Err(format!(
                "panorama_{face}.png: panorama faces must be equally sized squares"
            )
            .into());
        }
        if size == 0 {
            size = w;
            texels.reserve_exact((w * w * 4) as usize * files.len());
        }
        // CubeMapTexture copies each original image with flipY=true. Keep every texel.
        for row in data.chunks_exact((w * 4) as usize).rev() {
            texels.extend_from_slice(row);
        }
    }
    Ok((size, texels))
}

/// The first readable panorama face, its resource name, bytes and decoded image.
/// A missing face reports the resource name and every layer tried.
#[allow(clippy::type_complexity)]
fn load_face(
    root: &ResourceSource,
    defaults: &ResourceSource,
    face: u8,
) -> Result<(String, Vec<u8>, (u32, u32, Vec<u8>))> {
    let name = format!("{BACKGROUND}/panorama_{face}.png");
    let mut tried = Vec::new();
    for (index, layer) in [root, defaults].into_iter().enumerate() {
        let read = layer
            .read(&name)
            .map_err(|e| e.to_string())
            .and_then(|file| {
                let image = decode_bytes(&file).map_err(|e| e.to_string())?;
                Ok((file, image))
            });
        match read {
            Ok((file, image)) => return Ok((name, file, image)),
            Err(error) => tried.push(format!("layer {index} {name}: {error}")),
        }
    }
    Err(tried.join("; ").into())
}

fn projection(width: u32, height: u32, yaw: f32, pitch: f32) -> Mat4 {
    // CubeMap.render: 85-degree FOV, near/far 0.05/10, rotationX(PI), rotateX, rotateY.
    Mat4::perspective_rh(
        85.0f32.to_radians(),
        width as f32 / height.max(1) as f32,
        0.05,
        10.0,
    ) * Mat4::from_rotation_x(std::f32::consts::PI)
        * Mat4::from_rotation_x(pitch.to_radians())
        * Mat4::from_rotation_y(yaw.to_radians())
}

// Explicit cube geometry adapted from the MIT Android fork; see THIRD_PARTY_NOTICES.md.
fn cube_vertices() -> [[f32; 3]; 36] {
    let corners = [
        [-1.0, -1.0, -1.0],
        [1.0, -1.0, -1.0],
        [1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
    ];
    [
        4, 7, 6, 4, 6, 5, 5, 6, 2, 5, 2, 1, 1, 2, 3, 1, 3, 0, 0, 3, 7, 0, 7, 4, 7, 3, 2, 7, 2, 6,
        0, 4, 5, 0, 5, 1,
    ]
    .map(|i| corners[i])
}

fn reduced_texels(size: u32, pixels: Vec<u8>, maximum: u32) -> (u32, Vec<u8>) {
    let side = size.min(maximum.max(1));
    if side == size {
        return (size, pixels);
    }
    let face_bytes = (size * size * 4) as usize;
    let mut smaller = Vec::with_capacity((side * side * 4 * 6) as usize);
    for face in pixels.chunks_exact(face_bytes) {
        for y in 0..side {
            let (y0, y1) = (y * size / side, (y + 1) * size / side);
            for x in 0..side {
                let (x0, x1) = (x * size / side, (x + 1) * size / side);
                let mut sum = [0u64; 4];
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let at = ((sy * size + sx) * 4) as usize;
                        for channel in 0..4 {
                            sum[channel] += u64::from(face[at + channel]);
                        }
                    }
                }
                let count = u64::from((x1 - x0) * (y1 - y0));
                smaller.extend(sum.map(|value| ((value + count / 2) / count) as u8));
            }
        }
    }
    (side, smaller)
}

pub(super) struct Panorama {
    pipeline: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
    maximum_side: u32,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
    faces: Arc<Faces>,
    /// The cube and its bindings, while the title screen shows.
    cube: Option<wgpu::BindGroup>,
}

impl Panorama {
    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        faces: Arc<Faces>,
        gl: bool,
    ) -> Self {
        // CubeMapTexture's blur=true metadata: linear minification and magnification, no mips.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Title panorama linear filtering"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Title panorama projection"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Title panorama bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Title panorama shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("panorama.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Title panorama layout"),
            bind_group_layouts: &[Some(&layout)],
            ..Default::default()
        });
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Title panorama vertices"),
            contents: bytemuck::cast_slice(&cube_vertices()),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Title panorama"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_panorama"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                })],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_panorama"),
                compilation_options: wgpu::PipelineCompilationOptions {
                    constants: &[(
                        "HDR_WRITE_LIGHT",
                        f64::from(u8::from(format == super::LINEAR_FRAME)),
                    )],
                    ..Default::default()
                },
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            vertices,
            maximum_side: if cfg!(target_os = "android") && gl {
                256
            } else {
                u32::MAX
            },
            pipeline,
            layout,
            sampler,
            uniform,
            faces,
            cube: None,
        }
    }

    /// Replace the panorama faces (for example when the menu bundle's title artwork
    /// arrives while the boot renderer is still showing), dropping the old cube.
    pub(super) fn set_faces(&mut self, faces: Arc<Faces>) {
        self.faces = faces;
        self.cube = None;
    }

    /// Ready a title screen frame: the cube, made if it is not on the GPU.
    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        yaw: f32,
        pitch: f32,
    ) {
        self.prepare_view(device, queue, projection(width, height, yaw, pitch));
    }

    /// Ready a stereo VR title frame with the eye's own view-projection matrix (cube
    /// directions rotated into the game's camera-relative world; the cube's local axes
    /// match the flat projection's orientation through `Rz(PI)`).
    pub(super) fn prepare_view(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view_proj: Mat4,
    ) {
        queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::cast_slice(&view_proj.to_cols_array()),
        );
        if self.cube.is_none() {
            self.cube = Some(self.cube(device, queue));
        }
    }

    /// Give the cube's video memory back: no frame draws it until the title
    /// screen shows again.
    pub(super) fn release(&mut self) {
        self.cube = None;
    }

    fn cube(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::BindGroup {
        let (side, pixels) =
            reduced_texels(self.faces.size, self.faces.texels(), self.maximum_side);
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("Title panorama cube"),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 6,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &pixels,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::Cube),
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Title panorama resources"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Draw the cube `prepare` made for this frame.
    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(cube) = &self.cube else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, cube, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.draw(0..36, 0..1);
    }
}

/// `PanoramaRenderer`: accumulate rotation so changing speed does not jump
/// back to a different point on the cube. `now` is monotonic seconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rotation {
    last: f32,
    yaw: f32,
}
impl Rotation {
    pub fn update(&mut self, now: f32, speed: f32) -> f32 {
        self.yaw = (self.yaw - (now - self.last).max(0.0) * 2.0 * speed) % 360.0;
        self.last = now;
        self.yaw
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU32, Ordering},
    };

    /// One resource root: a pack overlay, or the game's own resources.
    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new(size: u32) -> Self {
            let fixture = Self::bare();
            for face in 0..6 {
                fixture.write(face, size, size);
            }
            fixture
        }
        /// A root with the faces' folder and none of the faces.
        fn bare() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let root = std::env::temp_dir().join(format!(
                "horizon-panorama-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            let fixture = Self(root);
            fs::create_dir_all(fixture.background()).unwrap();
            fixture
        }
        fn background(&self) -> std::path::PathBuf {
            self.0
                .join("assets/minecraft/textures/gui/title/background")
        }
        fn write(&self, face: u8, w: u32, h: u32) {
            let file =
                fs::File::create(self.background().join(format!("panorama_{face}.png"))).unwrap();
            let mut encoder = png::Encoder::new(file, w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let pixels: Vec<u8> = (0..h)
                .flat_map(|y| {
                    (0..w).flat_map(move |x| [face, (x % 251) as u8, (y % 253) as u8, 255])
                })
                .collect();
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn panorama_reduction_averages_each_face_without_mixing_faces() {
        let pixels = (0..6u8)
            .flat_map(|face| {
                [0u8, 2, 4, 6]
                    .into_iter()
                    .flat_map(move |delta| [face * 10 + delta, 20, 30, 255])
            })
            .collect();
        let (side, pixels) = reduced_texels(2, pixels, 1);
        assert_eq!(side, 1);
        assert_eq!(
            pixels,
            (0..6u8)
                .flat_map(|face| [face * 10 + 3, 20, 30, 255])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn cube_geometry_covers_six_faces_with_inward_triangles() {
        let mut faces = [0; 6];
        for triangle in cube_vertices().as_chunks::<3>().0 {
            let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(glam::Vec3::from_array);
            let normal = (b - a).cross(c - a);
            assert_eq!(normal.length_squared(), 16.0);
            assert!(normal.dot(a) < 0.0);
            let axis = (0..3).find(|&i| normal[i] != 0.0).unwrap();
            faces[axis * 2 + usize::from(a[axis] > 0.0)] += 1;
        }
        assert_eq!(faces, [2; 6]);
    }

    #[test]
    fn rotation_speed_changes_preserve_position() {
        let mut rotation = Rotation::default();
        assert_eq!(rotation.update(5.0, 1.0), -10.0);
        assert_eq!(rotation.update(10.0, 0.0), -10.0);
        assert_eq!(rotation.update(12.0, 0.5), -12.0);
        assert_eq!(rotation.update(13.0, 1.0), -14.0);
    }

    #[test]
    #[ignore = "daily"]
    fn original_resolution_texels_and_vanilla_cube_orientation_are_preserved() {
        let f = Fixture::new(1024);
        let faces = Faces::try_load(
            &ResourceSource::directory(f.0.clone()),
            &ResourceSource::directory(f.0.clone()),
        )
        .unwrap();
        assert_eq!(faces.size, 1024);
        // The texels decoded while loading, then decoded again for the next cube.
        let (loaded, again) = (faces.texels(), faces.texels());
        assert_eq!(loaded, again);
        assert_eq!(again.len(), 6 * 1024 * 1024 * 4);
        // CubeMapTexture's actual layer suffixes, with each source row flipped vertically.
        for (layer, source_face) in [1, 3, 5, 4, 0, 2].into_iter().enumerate() {
            for y in 0..1024 {
                for x in 0..1024 {
                    let at = ((layer * 1024 + y) * 1024 + x) * 4;
                    assert_eq!(
                        again[at..at + 4],
                        [source_face, (x % 251) as u8, ((1023 - y) % 253) as u8, 255]
                    );
                }
            }
        }
    }

    #[test]
    fn placeholders_load_and_incomplete_or_mismatched_cubes_fall_back() {
        let f = Fixture::new(1);
        assert_eq!(
            Faces::try_load(
                &ResourceSource::directory(f.0.clone()),
                &ResourceSource::directory(f.0.clone())
            )
            .unwrap()
            .size,
            1
        );
        f.write(5, 2, 1);
        assert!(
            Faces::try_load(
                &ResourceSource::directory(f.0.clone()),
                &ResourceSource::directory(f.0.clone())
            )
            .unwrap_err()
            .to_string()
            .contains("equally sized squares")
        );
        let fallback = Faces::load(
            &ResourceSource::directory(f.0.clone()),
            &ResourceSource::directory(f.0.clone()),
        );
        assert_eq!(fallback.texels(), [96, 110, 111, 255].repeat(6));
        f.write(5, 2, 2);
        assert!(
            Faces::try_load(
                &ResourceSource::directory(f.0.clone()),
                &ResourceSource::directory(f.0.clone())
            )
            .is_err()
        );
        fs::remove_file(f.background().join("panorama_5.png")).unwrap();
        assert!(
            Faces::try_load(
                &ResourceSource::directory(f.0.clone()),
                &ResourceSource::directory(f.0.clone())
            )
            .is_err()
        );
        assert_eq!(
            Faces::load(
                &ResourceSource::directory(f.0.clone()),
                &ResourceSource::directory(f.0.clone())
            )
            .size,
            1
        );
    }

    #[test]
    fn a_pack_without_a_face_keeps_vanillas_and_its_own_face_wins() {
        let vanilla = Fixture::new(4);
        // A pack that replaces one face of the cube: the other five are
        // still the game's, as the bottom of the pack stack provides them.
        let pack = Fixture::bare();
        pack.write(2, 4, 4);
        let faces = Faces::try_load(
            &ResourceSource::directory(pack.0.clone()),
            &ResourceSource::directory(vanilla.0.clone()),
        )
        .unwrap();
        assert_eq!(faces.size, 4);
        let texels = faces.texels();
        assert_eq!(texels.len(), 6 * 4 * 4 * 4);
        // Each face's red channel is its index (`face` above), and the cube
        // holds them in FACE_ORDER: layer 5 is face 2, the pack's, and layer 4
        // is face 0, which only the game's resources have.
        let red = |layer: usize, texel: usize| texels[(layer * 16 + texel) * 4];
        assert_eq!(red(5, 0), 2);
        assert_eq!(red(4, 0), 0);
    }

    #[test]
    fn a_missing_cube_names_every_path_it_tried() {
        let vanilla = Fixture::bare();
        let pack = Fixture::bare();
        let error = Faces::try_load(
            &ResourceSource::directory(pack.0.clone()),
            &ResourceSource::directory(vanilla.0.clone()),
        )
        .unwrap_err()
        .to_string();
        for layer in 0..2 {
            assert!(
                error.contains(&format!("layer {layer} {BACKGROUND}/panorama_1.png")),
                "{error}"
            );
        }
        // No layer completes the cube: the one-pixel grey placeholder, and the
        // window still has a title.
        let fallback = Faces::load(
            &ResourceSource::directory(pack.0.clone()),
            &ResourceSource::directory(vanilla.0.clone()),
        );
        assert_eq!((fallback.size, fallback.texels().len()), (1, 24));
    }

    #[test]
    fn archive_faces_survive_removal_and_decode_again_without_extraction() {
        use std::io::Write;
        let vanilla = Fixture::new(2);
        let pack = Fixture::bare();
        let jar = pack.0.join("panorama.jar");
        let mut writer = zip::ZipWriter::new(fs::File::create(&jar).unwrap());
        for face in 0..6 {
            let name = format!("{BACKGROUND}/panorama_{face}.png");
            writer
                .start_file(&name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer
                .write_all(&fs::read(vanilla.0.join(&name)).unwrap())
                .unwrap();
        }
        writer.finish().unwrap();
        let source = ResourceSource::archive(&jar).unwrap();
        // No directory contains the archive's faces when the consumer loads.
        fs::remove_dir_all(vanilla.background()).unwrap();
        let faces =
            Faces::try_load(&source, &ResourceSource::directory(vanilla.0.clone())).unwrap();
        fs::remove_file(&jar).unwrap();
        let loaded = faces.texels();
        assert_eq!(loaded.len(), 6 * 2 * 2 * 4);
        assert_eq!(faces.texels(), loaded);
        assert_eq!(fs::read_dir(pack.background()).unwrap().count(), 0);
    }

    #[test]
    fn cube_shader_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("panorama.wgsl")).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }

    #[test]
    fn vanilla_camera_centres_the_positive_z_face_and_pitches_ten_degrees() {
        let straight = projection(1920, 1080, 0.0, 0.0) * glam::Vec4::new(0.0, 0.0, 1.0, 1.0);
        assert!((straight.x / straight.w).abs() < 1e-6);
        assert!((straight.y / straight.w).abs() < 1e-6);
        assert!(straight.w > 0.0);
        let pitched = projection(1920, 1080, 0.0, 10.0) * glam::Vec4::new(0.0, 0.0, 1.0, 1.0);
        let expected_y = 10.0f32.to_radians().tan() / 42.5f32.to_radians().tan();
        assert!((pitched.y / pitched.w - expected_y).abs() < 1e-6);
    }
}
