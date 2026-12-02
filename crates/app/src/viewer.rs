// Farscreen — Copyright (C) 2026 Ryan L. Melvin
// SPDX-License-Identifier: GPL-3.0-only

//! The viewer window: the remote screen as one GPU texture, drawn scaled to
//! fit, with this computer's mouse and keyboard passed to the remote one.

use std::collections::HashMap;
use std::sync::Arc;

use farscreen_rfb::{Rect, button};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::keyboard::PhysicalKey;
use winit::window::{Window, WindowId};

use crate::keys::{self, Layout};
use crate::remote::{Remote, Screen, SharedScreen};

/// Sent to the window's thread from outside it.
#[derive(Debug)]
pub enum Wake {
    /// The shared screen has something new.
    Screen,
    /// The keyboard hook has taken keys for the viewer to collect.
    #[cfg_attr(not(windows), allow(dead_code))]
    Keys,
}

/// How the viewer treats the keyboard.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub layout: Layout,
    /// Take the Windows key and the shortcuts under Command from Windows while
    /// the viewer has the focus.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub capture_keys: bool,
    /// Log the modifier keys as they go to the Mac.
    pub verbose: bool,
}

/// A key held down, by who reported it: the window in the ordinary way, or the
/// keyboard hook, by Windows' code for the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Source {
    Window(PhysicalKey),
    #[cfg_attr(not(windows), allow(dead_code))]
    Hook(u32),
}

/// A screen with no session behind it: a grid with a one-pixel checker in the
/// middle and colour bars along the bottom. Scaling that blurs or drops lines
/// shows at once.
pub fn test_pattern(width: u16, height: u16) -> Screen {
    const BARS: [[u8; 3]; 7] = [
        [235, 235, 235],
        [235, 235, 16],
        [16, 235, 235],
        [16, 235, 16],
        [235, 16, 235],
        [235, 16, 16],
        [16, 16, 235],
    ];
    let mut screen = Screen::new(width, height);
    let (w, h) = (u32::from(width), u32::from(height));
    for (i, pixel) in screen.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let centre = x.abs_diff(w / 2) < 96 && y.abs_diff(h / 2) < 96;
        let rgb = if y >= h - h / 8 {
            BARS[(x * 7 / w) as usize]
        } else if centre {
            [if (x + y) % 2 == 0 { 255 } else { 0 }; 3]
        } else if x % 80 == 0 || y % 80 == 0 {
            [90, 110, 140]
        } else {
            [24, 28, (36 + y * 40 / h) as u8]
        };
        *pixel = [rgb[0], rgb[1], rgb[2], 255];
    }
    screen
}

/// The largest rectangle of the screen's shape that fits the window, centred:
/// `(x, y, width, height)` in window pixels.
pub fn fit(screen: (u32, u32), window: (u32, u32)) -> (f32, f32, f32, f32) {
    let (sw, sh) = (screen.0 as f32, screen.1 as f32);
    let (ww, wh) = (window.0 as f32, window.1 as f32);
    let scale = (ww / sw).min(wh / sh);
    let (w, h) = (sw * scale, sh * scale);
    ((ww - w) / 2.0, (wh - h) / 2.0, w, h)
}

/// The remote pixel under a point of the window. A point on the bars beside
/// the picture counts as the nearest edge of it.
pub fn to_screen(point: (f64, f64), screen: (u32, u32), window: (u32, u32)) -> (u16, u16) {
    let (x, y, w, h) = fit(screen, window);
    let along = |at: f64, start: f32, length: f32, pixels: u32| {
        let pixel = (at - f64::from(start)) / f64::from(length) * f64::from(pixels);
        pixel.floor().clamp(0.0, f64::from(pixels - 1)) as u16
    };
    (
        along(point.0, x, w, screen.0),
        along(point.1, y, h, screen.1),
    )
}

/// A first size for the window: the screen at full size if the monitor has room
/// for it, otherwise scaled down to fit comfortably.
pub fn first_size(screen: (u32, u32), monitor: (u32, u32)) -> (u32, u32) {
    let room = |have: u32, want: u32| 0.8 * have as f32 / want as f32;
    let scale = room(monitor.0, screen.0)
        .min(room(monitor.1, screen.1))
        .min(1.0);
    let scaled = |pixels: u32| ((pixels as f32 * scale).round() as u32).max(1);
    (scaled(screen.0), scaled(screen.1))
}

pub fn event_loop() -> Result<EventLoop<Wake>, String> {
    EventLoop::<Wake>::with_user_event()
        .build()
        .map_err(|e| format!("no display: {e}"))
}

/// Opens the viewer on `screen` and runs until its window closes. With a
/// `remote`, the mouse and keyboard go to it.
pub fn run(
    event_loop: EventLoop<Wake>,
    screen: SharedScreen,
    remote: Option<Remote>,
    title: String,
    settings: Settings,
) -> Result<(), String> {
    let mut app = App {
        screen,
        remote,
        title,
        settings,
        proxy: event_loop.create_proxy(),
        #[cfg(windows)]
        hook: None,
        gfx: None,
        error: None,
        cursor: None,
        buttons: 0,
        held: HashMap::new(),
        wheel: (0.0, 0.0),
        ended: false,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("event loop: {e}"))?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    screen: SharedScreen,
    remote: Option<Remote>,
    title: String,
    settings: Settings,
    #[cfg_attr(not(windows), allow(dead_code))]
    proxy: EventLoopProxy<Wake>,
    /// The keyboard hook, while keys are being taken from Windows.
    #[cfg(windows)]
    hook: Option<crate::winkeys::Hook>,
    gfx: Option<Gfx>,
    error: Option<String>,
    /// Where the pointer is on the remote screen, once it has entered the window.
    cursor: Option<(u16, u16)>,
    /// The mouse buttons held, as a pointer event's mask.
    buttons: u8,
    /// The keys held and the keysym each went down as, so each comes up as the
    /// same one whatever the modifiers have done since.
    held: HashMap<Source, u32>,
    /// Scrolling not yet amounting to a whole step, across and down.
    wheel: (f32, f32),
    /// The window already shows that the session ended.
    ended: bool,
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: String) {
        self.error = Some(error);
        event_loop.exit();
    }

    fn send_pointer(&self) {
        if let (Some(remote), Some((x, y))) = (&self.remote, self.cursor) {
            remote.pointer(self.buttons, x, y);
        }
    }

    /// A press and release of one of the wheel's buttons.
    fn wheel_step(&self, bit: u8) {
        if let (Some(remote), Some((x, y))) = (&self.remote, self.cursor) {
            remote.pointer(self.buttons | bit, x, y);
            remote.pointer(self.buttons, x, y);
        }
    }

    /// With `--verbose`, says which modifier went down or came up. Only
    /// modifiers: what is typed is nobody's business but the Mac's.
    fn log_modifier(&self, down: bool, keysym: u32) {
        if self.settings.verbose
            && let Some(name) = keys::modifier_name(keysym)
        {
            let way = if down { "down" } else { "up" };
            eprintln!("{name} {way} (keysym {keysym:#06x})");
        }
    }

    fn key_down(&mut self, source: Source, keysym: u32) {
        let Some(remote) = &self.remote else { return };
        match self.held.insert(source, keysym) {
            // Held and repeating.
            Some(was) if was == keysym => {}
            // A key that repeats as something else (Shift went down
            // meanwhile) first comes up as what it was.
            Some(was) => {
                remote.key(false, was);
                self.log_modifier(false, was);
                self.log_modifier(true, keysym);
            }
            None => self.log_modifier(true, keysym),
        }
        remote.key(true, keysym);
    }

    fn key_up(&mut self, source: Source) {
        if let (Some(remote), Some(keysym)) = (&self.remote, self.held.remove(&source)) {
            remote.key(false, keysym);
            self.log_modifier(false, keysym);
        }
    }

    /// Lets go of everything, so nothing stays down on the Mac when this
    /// window stops hearing about the keyboard.
    fn release_all(&mut self) {
        let held: Vec<Source> = self.held.keys().copied().collect();
        for source in held {
            self.key_up(source);
        }
        #[cfg(windows)]
        crate::winkeys::clear();
        if self.buttons != 0 {
            self.buttons = 0;
            self.send_pointer();
        }
    }

    /// Starts taking from Windows the keys it would keep for itself.
    #[cfg(windows)]
    fn capture_keys(&mut self) {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if self.remote.is_none() || !self.settings.capture_keys {
            return;
        }
        let Some(gfx) = &self.gfx else { return };
        let window = match gfx.window.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
            _ => return,
        };
        let proxy = self.proxy.clone();
        let installed = crate::winkeys::install(window, self.settings.layout, move || {
            // The window closing first is no failure.
            let _ = proxy.send_event(Wake::Keys);
        });
        match installed {
            Ok(hook) => self.hook = Some(hook),
            Err(e) => eprintln!("the Windows key and its shortcuts stay with Windows: {e}"),
        }
    }

    /// Only Windows keeps keys from its programs.
    #[cfg(not(windows))]
    fn capture_keys(&mut self) {}

    /// Sends on the keys the hook took.
    #[cfg(windows)]
    fn collect_taken_keys(&mut self) {
        for (vk, down) in crate::winkeys::collect() {
            if !down {
                self.key_up(Source::Hook(vk));
            } else if let Some(keysym) = crate::capture::keysym_for(vk, self.settings.layout) {
                self.key_down(Source::Hook(vk), keysym);
            }
        }
    }

    #[cfg(not(windows))]
    fn collect_taken_keys(&mut self) {}
}

impl ApplicationHandler<Wake> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let made = {
            let screen = crate::remote::lock(&self.screen);
            let monitor = event_loop
                .primary_monitor()
                .or_else(|| event_loop.available_monitors().next())
                .map_or((1280, 800), |m| (m.size().width, m.size().height));
            let (width, height) =
                first_size((u32::from(screen.width), u32::from(screen.height)), monitor);
            let attributes = Window::default_attributes()
                .with_title(&self.title)
                .with_inner_size(PhysicalSize::new(width, height));
            event_loop
                .create_window(attributes)
                .map_err(|e| format!("no window: {e}"))
                .and_then(|window| {
                    let display = event_loop.owned_display_handle();
                    pollster::block_on(Gfx::new(Arc::new(window), display, &screen))
                })
        };
        match made {
            Ok(gfx) => {
                self.gfx = Some(gfx);
                self.capture_keys();
            }
            Err(e) => self.fail(event_loop, e),
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Screen => {
                if let Some(gfx) = &self.gfx {
                    gfx.window.request_redraw();
                }
            }
            Wake::Keys => self.collect_taken_keys(),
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
                let synced = {
                    let mut screen = crate::remote::lock(&self.screen);
                    if screen.ended.is_some() && !self.ended {
                        self.ended = true;
                        gfx.window
                            .set_title(&format!("{} (disconnected)", self.title));
                        // Nobody is listening for keys any more: Windows
                        // gets its own back.
                        #[cfg(windows)]
                        {
                            self.hook = None;
                        }
                    }
                    gfx.sync(&mut screen)
                };
                match synced {
                    Ok(()) => gfx.render(),
                    Err(e) => self.fail(event_loop, e),
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some(gfx.to_screen(position));
                self.send_pointer();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let bit = match button {
                    MouseButton::Left => button::LEFT,
                    MouseButton::Middle => button::MIDDLE,
                    MouseButton::Right => button::RIGHT,
                    _ => return,
                };
                match state {
                    ElementState::Pressed => self.buttons |= bit,
                    ElementState::Released => self.buttons &= !bit,
                }
                self.send_pointer();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // A positive delta moves the content right or down, which is a
                // scroll to the left or up.
                let (across, down) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32 / 40.0, p.y as f32 / 40.0),
                };
                self.wheel.0 += across;
                self.wheel.1 += down;
                while self.wheel.1.abs() >= 1.0 {
                    let up = self.wheel.1 > 0.0;
                    self.wheel.1 -= if up { 1.0 } else { -1.0 };
                    self.wheel_step(if up {
                        button::WHEEL_UP
                    } else {
                        button::WHEEL_DOWN
                    });
                }
                while self.wheel.0.abs() >= 1.0 {
                    let left = self.wheel.0 > 0.0;
                    self.wheel.0 -= if left { 1.0 } else { -1.0 };
                    self.wheel_step(if left {
                        button::WHEEL_LEFT
                    } else {
                        button::WHEEL_RIGHT
                    });
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let source = Source::Window(event.physical_key);
                match event.state {
                    ElementState::Pressed => {
                        let layout = self.settings.layout;
                        if let Some(keysym) =
                            keys::keysym(&event.logical_key, event.location, layout)
                        {
                            self.key_down(source, keysym);
                        }
                    }
                    ElementState::Released => self.key_up(source),
                }
            }
            WindowEvent::Focused(false) => self.release_all(),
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
    sampler: wgpu::Sampler,
    /// The remote screen and the binding that draws it.
    texture: wgpu::Texture,
    binding: wgpu::BindGroup,
    /// The size and generation of the screen the texture was made for.
    screen: (u16, u16),
    generation: u64,
}

impl Gfx {
    async fn new(
        window: Arc<Window>,
        display: OwnedDisplayHandle,
        screen: &Screen,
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
        // A Retina screen, or two side by side, is wider than the 8192 pixels a
        // texture is allowed by default: ask for all the adapter can do.
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits {
                    max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
                    ..Default::default()
                },
                ..Default::default()
            })
            .await
            .map_err(|e| format!("no graphics device: {e}"))?;

        let size = window.inner_size();
        let config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("the graphics adapter cannot draw to this window")?;
        surface.configure(&device, &config);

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
        let (texture, binding) = Self::texture(&device, &pipeline, &sampler, screen)?;
        let mut gfx = Self {
            window,
            surface,
            config,
            device,
            queue,
            pipeline,
            sampler,
            texture,
            binding,
            screen: (screen.width, screen.height),
            generation: screen.generation,
        };
        gfx.upload(screen, screen.bounds());
        gfx.window.request_redraw();
        Ok(gfx)
    }

    /// A texture the size of the screen, and the binding that draws it. The
    /// screen's pixels are sRGB, and so is what the window shows.
    fn texture(
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        sampler: &wgpu::Sampler,
        screen: &Screen,
    ) -> Result<(wgpu::Texture, wgpu::BindGroup), String> {
        let most = device.limits().max_texture_dimension_2d;
        if u32::from(screen.width) > most || u32::from(screen.height) > most {
            return Err(format!(
                "the screen is {} by {} pixels, and this computer's graphics can show at most {most} either way",
                screen.width, screen.height
            ));
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("remote screen"),
            size: wgpu::Extent3d {
                width: u32::from(screen.width),
                height: u32::from(screen.height),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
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
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        Ok((texture, binding))
    }

    /// Copies one rectangle of the screen's pixels to the texture.
    fn upload(&mut self, screen: &Screen, rect: Rect) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        let stride = usize::from(screen.width) * 4;
        let start = usize::from(rect.y) * stride + usize::from(rect.x) * 4;
        let end = start + usize::from(rect.height - 1) * stride + usize::from(rect.width) * 4;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: u32::from(rect.x),
                    y: u32::from(rect.y),
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &screen.pixels[start..end],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride as u32),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: u32::from(rect.width),
                height: u32::from(rect.height),
                depth_or_array_layers: 1,
            },
        );
    }

    /// Brings the texture up to date with the screen and takes its dirty list.
    fn sync(&mut self, screen: &mut Screen) -> Result<(), String> {
        if screen.generation != self.generation || (screen.width, screen.height) != self.screen {
            let (texture, binding) =
                Self::texture(&self.device, &self.pipeline, &self.sampler, screen)?;
            (self.texture, self.binding) = (texture, binding);
            self.screen = (screen.width, screen.height);
            self.generation = screen.generation;
            screen.dirty = vec![screen.bounds()];
        }
        for rect in std::mem::take(&mut screen.dirty) {
            self.upload(screen, rect);
        }
        Ok(())
    }

    fn sizes(&self) -> ((u32, u32), (u32, u32)) {
        (
            (u32::from(self.screen.0), u32::from(self.screen.1)),
            (self.config.width, self.config.height),
        )
    }

    fn to_screen(&self, point: PhysicalPosition<f64>) -> (u16, u16) {
        let (screen, window) = self.sizes();
        to_screen((point.x, point.y), screen, window)
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width > 0 && size.height > 0 {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    fn render(&mut self) {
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
            let (screen, window) = self.sizes();
            let (x, y, w, h) = fit(screen, window);
            pass.set_viewport(x, y, w, h, 0.0, 1.0);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.binding, &[]);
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
        let screen = test_pattern(320, 200);
        assert_eq!(screen.pixels.len(), 320 * 200 * 4);
        assert_eq!(screen.pixels[3], 255);
    }

    #[test]
    fn a_point_in_the_window_is_a_pixel_of_the_screen() {
        // A screen shown at half size, with bars of 200 at the sides.
        let (screen, window) = ((1600, 1000), (1200, 500));
        assert_eq!(to_screen((200.0, 0.0), screen, window), (0, 0));
        assert_eq!(to_screen((200.4, 0.4), screen, window), (0, 0));
        assert_eq!(to_screen((600.0, 250.0), screen, window), (800, 500));
        assert_eq!(to_screen((999.9, 499.9), screen, window), (1599, 999));
    }

    #[test]
    fn a_point_on_the_bars_is_the_nearest_edge() {
        let (screen, window) = ((1600, 1000), (1200, 500));
        assert_eq!(to_screen((0.0, 250.0), screen, window), (0, 500));
        assert_eq!(to_screen((1199.0, 600.0), screen, window), (1599, 999));
        assert_eq!(to_screen((-50.0, -50.0), screen, window), (0, 0));
    }

    #[test]
    fn the_window_opens_no_larger_than_the_screen_or_the_monitor_allows() {
        // A Retina Mac on a 1080p monitor: scaled to four fifths of its height.
        assert_eq!(first_size((3456, 2234), (1920, 1080)), (1337, 864));
        // A small screen on a big monitor: its own size, not blown up.
        assert_eq!(first_size((1280, 800), (3840, 2160)), (1280, 800));
    }
}
