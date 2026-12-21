//! Single-threaded viewport runtime. OpenUSD's `Stage` is `Rc`-backed, so the
//! USD-owning app intentionally does not implement `Send`.

use std::error::Error;
use std::io;
use std::sync::Arc;

use agent_renderer::{Graph, RenderError, Resources, SurfaceTarget, WgpuRenderer};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId};

pub trait ViewportApp {
    fn graph(&self) -> &Graph;
    fn resources(&self) -> &Resources;
    fn ready(&self) -> bool {
        true
    }
    fn on_resize(&mut self, _width: u32, _height: u32) -> Result<(), RenderError> {
        Ok(())
    }
    fn on_event(&mut self, _event: &WindowEvent) {}
    fn before_render(
        &mut self,
        _renderer: &mut WgpuRenderer,
        _width: u32,
        _height: u32,
    ) -> Result<(), RenderError> {
        Ok(())
    }
    fn after_render(
        &mut self,
        _renderer: &mut WgpuRenderer,
        _width: u32,
        _height: u32,
    ) -> Result<(), RenderError> {
        Ok(())
    }
    /// Whether the viewport still needs frames.
    ///
    /// Once a frame has been drawn and nothing else changed, this answers false
    /// and `about_to_wait` stops asking for redraws: an idle window costs
    /// nothing. The default keeps a host that has no dirty tracking drawing at
    /// the event loop's pace.
    fn wants_redraw(&self) -> bool {
        true
    }
    fn should_exit(&self) -> bool {
        false
    }
}

struct WindowApp<App> {
    app: App,
    renderer: WgpuRenderer,
    window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    config: Option<wgpu::SurfaceConfiguration>,
    width: u32,
    height: u32,
    smoke: bool,
    failure: Option<String>,
}

impl<App: ViewportApp + 'static> WindowApp<App> {
    fn fail(&mut self, error: impl std::fmt::Display, event_loop: &ActiveEventLoop) {
        if self.failure.is_none() {
            self.failure = Some(error.to_string());
        }
        event_loop.exit();
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        self.width = width;
        self.height = height;
        if let (Some(surface), Some(config)) = (self.surface.as_ref(), self.config.as_mut()) {
            config.width = width;
            config.height = height;
            surface.configure(self.renderer.device(), config);
        }
        self.app.on_resize(width, height)?;
        self.renderer.prepare(self.app.resources())
    }

    fn draw(&mut self, event_loop: &ActiveEventLoop) -> Result<(), RenderError> {
        self.app
            .before_render(&mut self.renderer, self.width, self.height)?;
        if !self.app.ready() {
            return Ok(());
        }
        let surface = self
            .surface
            .as_ref()
            .ok_or_else(|| RenderError::Surface("viewport surface is not ready".into()))?;
        let config = self
            .config
            .as_ref()
            .ok_or_else(|| RenderError::Surface("viewport configuration is not ready".into()))?;
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                if self.smoke {
                    return Err(RenderError::Surface(
                        "surface did not provide a frame for smoke render".into(),
                    ));
                }
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                surface.configure(self.renderer.device(), config);
                if self.smoke {
                    return Err(RenderError::Surface(
                        "surface configuration was outdated for smoke render".into(),
                    ));
                }
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Validation => {
                return Err(RenderError::Surface(
                    "surface was lost or rejected its configuration".into(),
                ));
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let target = SurfaceTarget {
            view: &view,
            format: config.format,
            width: config.width,
            height: config.height,
        };
        self.renderer
            .render_surface(self.app.graph(), self.app.resources(), &target)?;
        self.app
            .after_render(&mut self.renderer, self.width, self.height)?;
        self.renderer.queue().present(frame);
        if self.smoke || self.app.should_exit() {
            event_loop.exit();
        }
        Ok(())
    }
}

impl<App: ViewportApp + 'static> ApplicationHandler for WindowApp<App> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let created: Result<(), RenderError> = (|| {
            let window = Arc::new(
                event_loop
                    .create_window(
                        WindowAttributes::default()
                            .with_title("agent-animation")
                            .with_inner_size(LogicalSize::new(self.width, self.height)),
                    )
                    .map_err(|error| RenderError::Surface(error.to_string()))?,
            );
            let size = window.inner_size();
            let surface = self
                .renderer
                .instance()
                .create_surface(window.clone())
                .map_err(|error| RenderError::Surface(error.to_string()))?;
            let mut config = surface
                .get_default_config(self.renderer.adapter(), size.width, size.height)
                .ok_or_else(|| {
                    RenderError::Surface("surface has no default configuration".into())
                })?;
            // The shaders write linear colour and leave the sRGB encode to the
            // target, the way the offscreen check does. A swapchain format
            // without the sRGB suffix presents those linear values as though
            // they were already encoded, which sinks every midtone — so take
            // the sRGB variant whenever the surface offers one, and let the
            // window show what the checked render shows.
            if let Some(format) = surface
                .get_capabilities(self.renderer.adapter())
                .formats
                .into_iter()
                .find(wgpu::TextureFormat::is_srgb)
            {
                config.format = format;
            }
            surface.configure(self.renderer.device(), &config);
            self.surface = Some(surface);
            self.config = Some(config);
            self.window = Some(window);
            self.resize(size.width, size.height)?;
            if let Some(window) = self.window.as_ref() {
                window.request_redraw();
            }
            Ok(())
        })();
        if let Err(error) = created {
            self.fail(error, event_loop);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self.window.as_ref().map(|window| window.id()) != Some(window_id) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Err(error) = self.resize(size.width, size.height) {
                    self.fail(error, event_loop);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw(event_loop) {
                    self.fail(error, event_loop);
                }
            }
            event => self.app.on_event(&event),
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.should_exit() {
            event_loop.exit();
            return;
        }
        if !self.smoke
            && self.app.wants_redraw()
            && let Some(window) = self.window.as_ref()
        {
            window.request_redraw();
        }
    }
}

pub fn run_viewport<App: ViewportApp + 'static>(
    renderer: WgpuRenderer,
    app: App,
    smoke: bool,
) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::new()?;
    let mut window = WindowApp {
        app,
        renderer,
        window: None,
        surface: None,
        config: None,
        width: 960,
        height: 720,
        smoke,
        failure: None,
    };
    event_loop.run_app(&mut window)?;
    if let Some(failure) = window.failure {
        return Err(io::Error::other(failure).into());
    }
    Ok(())
}
