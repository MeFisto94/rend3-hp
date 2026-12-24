#![cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]

use std::{future::Future, marker::PhantomData, pin::Pin, sync::Arc};

use glam::UVec2;
use rend3::{
    types::{Handedness, SampleCount, Surface, TextureFormat},
    InstanceAdapterDevice, Renderer, ShaderPreProcessor,
};
use rend3_routine::base::BaseRenderGraph;
use wgpu::{CurrentSurfaceTexture, Instance, PresentMode};
use winit::{
    application::ApplicationHandler,
    error::EventLoopError,
    event::{DeviceEvent, DeviceId, Event, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowAttributes, WindowId},
};

mod assets;
mod grab;

pub use assets::*;
pub use grab::*;
pub use parking_lot::{Mutex, MutexGuard};

pub struct WindowingSetup<'a, T: 'static = ()> {
    pub event_loop: &'a EventLoop<T>,
    pub window: &'a Window,
}

/// Context passed to the setup function. Contains
/// everything needed to setup examples
pub struct SetupContext<'a, T: 'static = ()> {
    pub windowing: Option<WindowingSetup<'a, T>>,
    pub renderer: &'a Arc<Renderer>,
    pub routines: &'a Arc<DefaultRoutines>,
    pub surface_format: rend3::types::TextureFormat,
    pub resolution: UVec2,
    pub scale_factor: f32,
}

/// Context passed to the event handler.
pub struct EventContext<'a> {
    pub window: Option<&'a Window>,
    pub renderer: &'a Arc<Renderer>,
    pub routines: &'a Arc<DefaultRoutines>,
    pub base_rendergraph: &'a BaseRenderGraph,
    pub resolution: UVec2,
    pub control_flow: &'a mut dyn FnMut(winit::event_loop::ControlFlow),
    pub event_loop_window_target: &'a ActiveEventLoop,
}

pub struct RedrawContext<'a> {
    pub window: Option<&'a Window>,
    pub renderer: &'a Arc<Renderer>,
    pub routines: &'a Arc<DefaultRoutines>,
    pub base_rendergraph: &'a BaseRenderGraph,
    pub surface_texture: &'a wgpu::Texture,
    pub resolution: UVec2,
    pub control_flow: &'a mut dyn FnMut(winit::event_loop::ControlFlow),
    pub event_loop_window_target: Option<&'a ActiveEventLoop>,
    pub delta_t_seconds: f32,
}

pub trait App<T: 'static = ()> {
    /// The handedness of the coordinate system of the renderer.
    const HANDEDNESS: Handedness;

    fn register_logger(&mut self) {
        #[cfg(target_arch = "wasm32")]
        console_log::init().unwrap();

        #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
        if let Err(e) =
            env_logger::builder().filter_module("rend3", log::LevelFilter::Info).parse_default_env().try_init()
        {
            eprintln!("Error registering logger from Rend3 framework: {:?}", e);
            // probably ran two runs in sequence and initialized twice
        };
    }

    fn register_panic_hook(&mut self) {
        #[cfg(target_arch = "wasm32")]
        std::panic::set_hook(Box::new(console_error_panic_hook::hook));
    }

    fn create_window(&mut self, window_attributes: WindowAttributes) -> Result<(EventLoop<T>, Window), EventLoopError> {
        profiling::scope!("creating window");

        let event_loop = EventLoop::with_user_event().build()?;
        // The setup needs the window before the event loop runs. This has to change with winit 0.31, which only allows
        // to create windows from within the event loop.
        #[allow(deprecated)]
        let window = event_loop.create_window(window_attributes).expect("Could not build window");

        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::WindowExtWebSys;

            let canvas = window.canvas().unwrap();
            let style = canvas.style();
            style.set_property("width", "100%").unwrap();
            style.set_property("height", "100%").unwrap();

            web_sys::window()
                .and_then(|win| win.document())
                .and_then(|doc| doc.body())
                .and_then(|body| body.append_child(&canvas).ok())
                .expect("couldn't append canvas to document body");
        }

        Ok((event_loop, window))
    }

    fn create_iad<'a>(
        &'a mut self,
    ) -> Pin<Box<dyn Future<Output = Result<InstanceAdapterDevice, rend3::RendererInitializationError>> + 'a>> {
        Box::pin(async move { rend3::create_iad(None, None, None, None).await })
    }

    fn create_base_rendergraph(&mut self, renderer: &Arc<Renderer>, spp: &mut ShaderPreProcessor) -> BaseRenderGraph {
        BaseRenderGraph::new(renderer, spp, 1)
    }

    /// Determines the sample count used, this may change dynamically. This
    /// function is what the framework actually calls, so overriding this
    /// will always use the right values.
    ///
    /// It is called on main events cleared and things are remade if this
    /// changes.
    fn sample_count(&self) -> SampleCount;

    fn present_mode(&self) -> rend3::types::PresentMode {
        rend3::types::PresentMode::Fifo
    }

    /// Determines the scale factor used
    fn scale_factor(&self) -> f32 {
        1.0
    }

    /// Set up the rendering environment. Called once at startup.
    fn setup(&mut self, context: SetupContext<'_, T>) {
        let _ = context;
    }

    /// Handle a non-redraw event.
    fn handle_event(&mut self, context: EventContext, event: Event<T>) {
        let _ = (context, event);
    }

    /// Handle a redraw event.
    fn handle_redraw(&mut self, context: RedrawContext<'_>);

    /// Called after each redraw for post-processing, if needed.
    /// By default, this queues another redraw.
    /// That behavior is not appropriate on some platforms.
    /// Ref: Issue 570.
    /// This gives the application the option of overriding that behavior.
    fn handle_redraw_done(&mut self, window: &Window) {
        window.request_redraw(); // just queue a redraw.
    }
}

pub fn lock<T>(lock: &parking_lot::Mutex<T>) -> parking_lot::MutexGuard<'_, T> {
    #[cfg(target_arch = "wasm32")]
    let guard = lock.try_lock().expect("Could not lock mutex on single-threaded wasm. Do not hold locks open while an .await causes you to yield execution.");
    #[cfg(not(target_arch = "wasm32"))]
    let guard = lock.lock();

    guard
}

pub struct DefaultRoutines {
    pub pbr: Mutex<rend3_routine::pbr::PbrRoutine>,
    pub skybox: Mutex<rend3_routine::skybox::SkyboxRoutine>,
    pub tonemapping: Mutex<rend3_routine::tonemapping::TonemappingRoutine>,
}

pub async fn async_start<A: App<T> + 'static, T: 'static>(mut app: A, window_attributes: WindowAttributes) {
    app.register_logger();
    app.register_panic_hook();

    // Create the window invisible until we are rendering
    let (event_loop, window) = app.create_window(window_attributes.with_visible(false)).unwrap();
    let window = Arc::new(window);
    let window_size = window.inner_size();

    let iad = app.create_iad().await.unwrap();

    // The one line of unsafe needed. We just need to guarentee that the window
    // outlives the use of the surface.
    //
    // Android has to defer the surface until `Resumed` is fired. This doesn't fire
    // on other platforms though :|
    let surface = if cfg!(target_os = "android") {
        None
    } else {
        Some(Arc::new(iad.instance.create_surface(window.clone()).unwrap()))
    };

    // Make us a renderer.
    let renderer =
        rend3::Renderer::new(iad.clone(), A::HANDEDNESS, Some(window_size.width as f32 / window_size.height as f32))
            .unwrap();

    // Get the preferred format for the surface.
    //
    // Assume android supports Rgba8Srgb, as it has 100% device coverage
    let format = surface.as_ref().map_or(TextureFormat::Rgba8UnormSrgb, |s| {
        let caps = s.get_capabilities(&iad.adapter);
        let format = caps.formats[0];

        // Configure the surface to be ready for rendering.
        rend3::configure_surface(
            s,
            &iad.device,
            format,
            glam::UVec2::new(window_size.width, window_size.height),
            rend3::types::PresentMode::Fifo,
        );

        format
    });

    let mut spp = rend3::ShaderPreProcessor::new();
    rend3_routine::builtin_shaders(&mut spp);

    let base_rendergraph = app.create_base_rendergraph(&renderer, &mut spp);
    let mut data_core = renderer.data_core.lock();
    let routines = Arc::new(DefaultRoutines {
        pbr: Mutex::new(rend3_routine::pbr::PbrRoutine::new(
            &renderer,
            &mut data_core,
            &spp,
            &base_rendergraph.interfaces,
        )),
        skybox: Mutex::new(rend3_routine::skybox::SkyboxRoutine::new(&renderer, &spp, &base_rendergraph.interfaces)),
        tonemapping: Mutex::new(rend3_routine::tonemapping::TonemappingRoutine::new(
            &renderer,
            &spp,
            &base_rendergraph.interfaces,
            format,
        )),
    });
    drop(data_core);

    app.setup(SetupContext {
        windowing: Some(WindowingSetup { event_loop: &event_loop, window: &window }),
        renderer: &renderer,
        routines: &routines,
        surface_format: format,
        resolution: UVec2::new(window_size.width, window_size.height),
        scale_factor: window.scale_factor() as f32,
    });

    // We're ready, so lets make things visible
    window.set_visible(true);

    let surface_info = StoredSurfaceInfo {
        size: glam::UVec2::new(window_size.width, window_size.height),
        scale_factor: app.scale_factor(),
        sample_count: app.sample_count(),
        present_mode: app.present_mode(),
        requires_reconfigure: true,
        minimized: false,
    };

    let handler = AppHandler {
        app,
        window,
        instance: iad.instance,
        surface,
        format,
        surface_info,
        renderer,
        routines,
        base_rendergraph,
        suspended: cfg!(target_os = "android"),
        redraw_skipped: false,
        previous_time: web_time::Instant::now(),
        _phantom: PhantomData,
    };

    cfg_if::cfg_if! {
        if #[cfg(target_arch = "wasm32")] {
            use winit::platform::web::EventLoopExtWebSys;
            event_loop.spawn_app(handler);
        } else {
            let mut handler = handler;
            let _ = event_loop.run_app(&mut handler);
        }
    }
}

/// Runs an [`App`] within the event loop of winit.
struct AppHandler<A, T: 'static> {
    app: A,
    window: Arc<Window>,
    instance: Arc<Instance>,
    /// `None` while the application is suspended.
    surface: Option<Arc<Surface<'static>>>,
    format: TextureFormat,
    surface_info: StoredSurfaceInfo,
    renderer: Arc<Renderer>,
    routines: Arc<DefaultRoutines>,
    base_rendergraph: BaseRenderGraph,
    suspended: bool,
    /// A redraw was requested while there was nothing to draw to.
    redraw_skipped: bool,
    previous_time: web_time::Instant,
    _phantom: PhantomData<fn() -> T>,
}

impl<A: App<T>, T: 'static> AppHandler<A, T> {
    fn handle_event(&mut self, event_loop: &ActiveEventLoop, event: Event<T>) {
        self.handle_surface(&event);

        match event {
            // Close button was clicked, we should close.
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => event_loop.exit(),
            Event::WindowEvent { event: WindowEvent::RedrawRequested, .. } => self.handle_redraw(event_loop),
            event => self.app.handle_event(
                EventContext {
                    window: Some(&self.window),
                    renderer: &self.renderer,
                    routines: &self.routines,
                    base_rendergraph: &self.base_rendergraph,
                    resolution: self.surface_info.size,
                    // TODO: This doesn't have an effect.
                    control_flow: &mut |_: ControlFlow| {},
                    event_loop_window_target: event_loop,
                },
                event,
            ),
        }
    }

    fn handle_redraw(&mut self, event_loop: &ActiveEventLoop) {
        let surface = match self.surface.as_ref() {
            Some(surface) if !self.suspended && !self.surface_info.minimized => surface,
            _ => {
                self.redraw_skipped = true;
                return;
            }
        };

        if self.surface_info.requires_reconfigure {
            rend3::configure_surface(
                surface,
                &self.renderer.device,
                self.format,
                self.surface_info.size,
                self.surface_info.present_mode,
            );
            self.surface_info.requires_reconfigure = false;
        }

        let surface_texture = match surface.get_current_texture() {
            CurrentSurfaceTexture::Success(texture) | CurrentSurfaceTexture::Suboptimal(texture) => texture,
            CurrentSurfaceTexture::Outdated => {
                self.surface_info.requires_reconfigure = true;
                self.window.request_redraw();
                return;
            }
            CurrentSurfaceTexture::Timeout => {
                self.window.request_redraw();
                return;
            }
            CurrentSurfaceTexture::Occluded => {
                self.redraw_skipped = true;
                return;
            }
            CurrentSurfaceTexture::Lost => {
                log::warn!("Surface lost, creating a new one");
                // The window can't have two of them at the same time.
                self.surface = None;
                self.create_surface();
                self.window.request_redraw();
                return;
            }
            CurrentSurfaceTexture::Validation => panic!("Invalid use of the surface"),
        };

        let current_time = web_time::Instant::now();
        let delta_t_seconds = (current_time - self.previous_time).as_secs_f32();
        self.previous_time = current_time;

        self.app.handle_redraw(RedrawContext {
            window: Some(&self.window),
            renderer: &self.renderer,
            routines: &self.routines,
            base_rendergraph: &self.base_rendergraph,
            surface_texture: &surface_texture.texture,
            resolution: self.surface_info.size,
            // TODO: This doesn't have an effect.
            control_flow: &mut |_: ControlFlow| {},
            event_loop_window_target: Some(event_loop),
            delta_t_seconds,
        });

        self.renderer.queue.present(surface_texture);

        self.app.handle_redraw_done(&self.window); // standard action is to redraw, but that can be overridden.
    }

    fn handle_surface(&mut self, event: &Event<T>) {
        match *event {
            Event::Resumed => {
                if self.surface.is_none() {
                    self.create_surface();
                }
                self.suspended = false;
                self.repeat_skipped_redraw();
            }
            Event::Suspended => {
                self.surface = None;
                self.suspended = true;
            }
            Event::WindowEvent { event: WindowEvent::Occluded(false), .. } => self.repeat_skipped_redraw(),
            Event::WindowEvent { event: WindowEvent::Resized(size), .. } => {
                log::debug!("resize {:?}", size);
                let size = UVec2::new(size.width, size.height);

                self.surface_info.minimized = size.x == 0 || size.y == 0;
                if self.surface_info.minimized {
                    return;
                }

                self.surface_info.size = size;
                self.surface_info.scale_factor = self.app.scale_factor();
                self.surface_info.sample_count = self.app.sample_count();
                self.surface_info.present_mode = self.app.present_mode();
                self.surface_info.requires_reconfigure = true;

                // Tell the renderer about the new aspect ratio.
                self.renderer.set_aspect_ratio(size.x as f32 / size.y as f32);

                self.repeat_skipped_redraw();
            }
            _ => {}
        }
    }

    fn create_surface(&mut self) {
        self.surface = Some(Arc::new(self.instance.create_surface(self.window.clone()).unwrap()));
        self.surface_info.requires_reconfigure = true;
    }

    /// Applications usually request the next redraw when they are done with the current one. If one is lost, they would
    /// stop to draw.
    fn repeat_skipped_redraw(&mut self) {
        if std::mem::take(&mut self.redraw_skipped) {
            self.window.request_redraw();
        }
    }
}

impl<A: App<T>, T: 'static> ApplicationHandler<T> for AppHandler<A, T> {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        self.handle_event(event_loop, Event::NewEvents(cause));
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_event(event_loop, Event::Resumed);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: T) {
        self.handle_event(event_loop, Event::UserEvent(event));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        self.handle_event(event_loop, Event::WindowEvent { window_id, event });
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, device_id: DeviceId, event: DeviceEvent) {
        self.handle_event(event_loop, Event::DeviceEvent { device_id, event });
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_event(event_loop, Event::AboutToWait);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_event(event_loop, Event::Suspended);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_event(event_loop, Event::LoopExiting);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_event(event_loop, Event::MemoryWarning);
    }
}

struct StoredSurfaceInfo {
    size: UVec2,
    scale_factor: f32,
    sample_count: SampleCount,
    present_mode: PresentMode,
    requires_reconfigure: bool,
    minimized: bool,
}

pub fn start<A: App<T> + 'static, T: 'static>(app: A, window_attributes: WindowAttributes) {
    #[cfg(target_arch = "wasm32")]
    {
        wasm_bindgen_futures::spawn_local(async_start(app, window_attributes));
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        pollster::block_on(async_start(app, window_attributes));
    }
}
