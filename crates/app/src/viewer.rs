// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The viewer window: the remote screen as one GPU texture, drawn scaled to fit.
//!
//! There is no connection behind it yet, so it shows a test pattern the size of
//! a Mac display.

use std::sync::Arc;

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, OwnedDisplayHandle};
use winit::window::{Window, WindowId};

/// The remote screen's pixels: tightly packed RGBA rows, top to bottom.
pub struct Framebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Framebuffer {
    /// A grid with a one-pixel checker in the middle and colour bars along the
    /// bottom: scaling that blurs or drops lines shows at once.
    pub fn test_pattern(width: u32, height: u32) -> Self {
        const BARS: [[u8; 3]; 7] = [
            [235, 235, 235],
            [235, 235, 16],
            [16, 235, 235],
            [16, 235, 16],
            [235, 16, 235],
            [235, 16, 16],
            [16, 16, 235],
        ];
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let centre = x.abs_diff(width / 2) < 96 && y.abs_diff(height / 2) < 96;
                let rgb = if y >= height - height / 8 {
                    BARS[(x * 7 / width) as usize]
                } else if centre {
                    [if (x + y) % 2 == 0 { 255 } else { 0 }; 3]
                } else if x % 80 == 0 || y % 80 == 0 {
                    [90, 110, 140]
                } else {
                    [24, 28, (36 + y * 40 / height) as u8]
                };
                pixels.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }
}

/// The largest rectangle of the framebuffer's shape that fits the window,
/// centred: `(x, y, width, height)` in window pixels.
pub fn fit(framebuffer: (u32, u32), window: (u32, u32)) -> (f32, f32, f32, f32) {
    let (fw, fh) = (framebuffer.0 as f32, framebuffer.1 as f32);
    let (ww, wh) = (window.0 as f32, window.1 as f32);
    let scale = (ww / fw).min(wh / fh);
    let (w, h) = (fw * scale, fh * scale);
    ((ww - w) / 2.0, (wh - h) / 2.0, w, h)
}

/// Opens the viewer and runs until its window closes.
pub fn run() -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("no display: {e}"))?;
    let mut app = App {
        framebuffer: Framebuffer::test_pattern(1728, 1117),
        gfx: None,
        error: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("event loop: {e}"))?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    framebuffer: Framebuffer,
    gfx: Option<Gfx>,
    error: Option<String>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Farscreen")
            .with_inner_size(LogicalSize::new(1152.0, 745.0));
        let made = event_loop
            .create_window(attributes)
            .map_err(|e| format!("no window: {e}"))
            .and_then(|window| {
                let display = event_loop.owned_display_handle();
                pollster::block_on(Gfx::new(Arc::new(window), display, &self.framebuffer))
            });
        match made {
            Ok(gfx) => self.gfx = Some(gfx),
            Err(e) => {
                self.error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(gfx) = &mut self.gfx else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                gfx.resize(size);
                gfx.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                gfx.render((self.framebuffer.width, self.framebuffer.height))
            }
            _ => {}
        }
    }
}

/// The window's GPU state.
struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::BindGroup,
}

impl Gfx {
    async fn new(
        window: Arc<Window>,
        display: OwnedDisplayHandle,
        framebuffer: &Framebuffer,
    ) -> Result<Self, String> {
        // `from_env`: WGPU_BACKEND picks the backend (dx12, vulkan, gl) for a run.
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)),
        );
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("no drawing surface: {e}"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no graphics adapter: {e}"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| format!("no graphics device: {e}"))?;

        let size = window.inner_size();
        let config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the graphics adapter cannot draw to this window")?;
        surface.configure(&device, &config);

        // The remote screen. Its pixels are sRGB, and so is what the window shows.
        let extent = wgpu::Extent3d {
            width: framebuffer.width,
            height: framebuffer.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("remote screen"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            &framebuffer.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * framebuffer.width),
                rows_per_image: Some(framebuffer.height),
            },
            extent,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("remote screen"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let shader = device.create_shader_module(wgpu::include_wgsl!("screen.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("remote screen"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                targets: &[Some(config.format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let screen = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("remote screen"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        Ok(Self {
            window,
            surface,
            config,
            device,
            queue,
            pipeline,
            screen,
        })
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width > 0 && size.height > 0 {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    fn render(&mut self, framebuffer: (u32, u32)) {
        use wgpu::CurrentSurfaceTexture as Current;
        let frame = match self.surface.get_current_texture() {
            Current::Success(frame) => frame,
            // The surface went stale (a resize, a display change): set it up
            // again and draw on the next frame.
            Current::Suboptimal(_) | Current::Outdated | Current::Lost => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return;
            }
            // Hidden, or the frame is late: there is nothing to draw to. The
            // next redraw the system asks for tries again.
            Current::Timeout | Current::Occluded | Current::Validation => return,
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("remote screen"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let (x, y, w, h) = fit(framebuffer, (self.config.width, self.config.height));
            pass.set_viewport(x, y, w, h, 0.0, 1.0);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.screen, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wider_window_bars_the_sides() {
        assert_eq!(
            fit((1600, 1000), (2000, 1000)),
            (200.0, 0.0, 1600.0, 1000.0)
        );
    }

    #[test]
    fn a_taller_window_bars_top_and_bottom() {
        assert_eq!(fit((1600, 1000), (800, 800)), (0.0, 150.0, 800.0, 500.0));
    }

    #[test]
    fn the_test_pattern_fills_its_frame() {
        let fb = Framebuffer::test_pattern(320, 200);
        assert_eq!(fb.pixels.len(), 320 * 200 * 4);
    }
}
