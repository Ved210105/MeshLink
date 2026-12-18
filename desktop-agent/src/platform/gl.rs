//! OpenGL surface + context wrapper for the lazy `egui` popup window.
//!
//! Isolated under `desktop-agent/src/platform/` so every UI module stays `#![forbid(unsafe_code)]`.

use std::sync::Arc;

use egui_glow::glow;
use glutin::context::PossiblyCurrentContext;
use glutin::surface::{Surface, WindowSurface};
use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

pub struct GlWindowSurface {
    pub window: Window,
    pub gl_surface: Surface<WindowSurface>,
    pub gl_context: PossiblyCurrentContext,
    pub gl: Arc<glow::Context>,
    /// The window and GL surface have an alpha channel composited by the OS.
    pub transparent: bool,
    /// Content extends under a transparent title bar (macOS full-size content view).
    pub unified_titlebar: bool,
}

/// Window creation options for the Hub.
pub struct GlWindowOptions<'a> {
    pub title: &'a str,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    /// Open zoomed/maximized (restores the state the user left the window in).
    pub maximized: bool,
    /// macOS: hide the title text and draw content under a transparent title bar.
    pub unified_titlebar: bool,
    /// Request a transparent window + alpha-capable GL config (for behind-window blur).
    pub transparent: bool,
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn create_gl_window(
    _: &ActiveEventLoop,
    opts: GlWindowOptions<'_>,
) -> Result<GlWindowSurface, String> {
    let _ = (
        opts.title,
        opts.width,
        opts.height,
        opts.min_width,
        opts.min_height,
        opts.maximized,
        opts.transparent,
        opts.unified_titlebar,
    );
    Err("OpenGL window creation is only supported on macOS and Windows".to_string())
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
/// Create the winit window + OpenGL context without panicking if no GL config is available.
pub fn create_gl_window(
    event_loop: &ActiveEventLoop,
    opts: GlWindowOptions<'_>,
) -> Result<GlWindowSurface, String> {
    use glutin::config::ConfigTemplateBuilder;
    use glutin::context::{ContextApi, ContextAttributesBuilder};
    use glutin::display::{Display, DisplayApiPreference, GetGlDisplay};
    use glutin::prelude::*;
    use glutin::surface::SurfaceAttributesBuilder;
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
    use std::num::NonZeroU32;
    use winit::dpi::LogicalSize;

    let title = opts.title;
    let attrs = Window::default_attributes()
        .with_title(title)
        .with_inner_size(LogicalSize::new(opts.width, opts.height))
        .with_min_inner_size(LogicalSize::new(opts.min_width, opts.min_height))
        .with_resizable(true)
        .with_maximized(opts.maximized)
        .with_transparent(opts.transparent);
    #[cfg(target_os = "macos")]
    let attrs = if opts.unified_titlebar {
        use winit::platform::macos::WindowAttributesExtMacOS;
        attrs
            .with_titlebar_transparent(true)
            .with_title_hidden(true)
            .with_fullsize_content_view(true)
    } else {
        attrs
    };

    let raw_display = event_loop
        .display_handle()
        .map_err(|e| format!("display handle: {e}"))?
        .as_raw();

    #[cfg(target_os = "windows")]
    let (window, gl_config) = {
        let window = event_loop
            .create_window(attrs)
            .map_err(|e| format!("create_window: {e}"))?;
        let raw_window = window
            .window_handle()
            .map_err(|e| format!("window handle: {e}"))?
            .as_raw();
        let pref = DisplayApiPreference::Wgl(Some(raw_window));
        // SAFETY: `raw_display` and `raw_window` are valid live OS handles on this thread.
        let gl_display = unsafe { Display::new(raw_display, pref) }
            .map_err(|e| format!("gl Display::new: {e}"))?;
        let preferred = ConfigTemplateBuilder::new()
            .with_alpha_size(8)
            .with_transparency(opts.transparent)
            .compatible_with_native_window(raw_window)
            .build();
        // SAFETY: `gl_display` is valid and `preferred` is compatible with `raw_window`.
        let mut found = unsafe { gl_display.find_configs(preferred) }
            .ok()
            .and_then(|mut it| it.next());
        if found.is_none() {
            let fallback = ConfigTemplateBuilder::new()
                .with_alpha_size(8)
                .compatible_with_native_window(raw_window)
                .build();
            // SAFETY: `gl_display` is valid and `fallback` is compatible with `raw_window`.
            found = unsafe { gl_display.find_configs(fallback) }
                .map_err(|e| format!("gl find_configs: {e}"))?
                .next();
        }
        let gl_config = found.ok_or_else(|| "no OpenGL configuration available".to_string())?;
        (window, gl_config)
    };

    #[cfg(target_os = "macos")]
    let (window, gl_config) = {
        let pref = DisplayApiPreference::Cgl;
        // SAFETY: `raw_display` is a valid live macOS display handle on the main thread.
        let gl_display = unsafe { Display::new(raw_display, pref) }
            .map_err(|e| format!("gl Display::new: {e}"))?;
        let template = ConfigTemplateBuilder::new()
            .with_alpha_size(8)
            .with_transparency(opts.transparent)
            .build();
        // SAFETY: `gl_display` is valid on the main thread.
        let gl_config = unsafe { gl_display.find_configs(template) }
            .map_err(|e| format!("gl find_configs: {e}"))?
            .next()
            .ok_or_else(|| "no OpenGL configuration available".to_string())?;
        let window = glutin_winit::finalize_window(event_loop, attrs, &gl_config)
            .map_err(|e| format!("finalize_window: {e}"))?;
        (window, gl_config)
    };

    let raw_handle = window
        .window_handle()
        .map_err(|e| format!("window handle: {e}"))?
        .as_raw();
    let gl_display = gl_config.display();

    let ctx_attrs = ContextAttributesBuilder::new()
        .with_context_api(ContextApi::OpenGl(None))
        .build(Some(raw_handle));
    // SAFETY: `raw_handle` belongs to `window`, which stays alive for the lifetime of the context.
    let not_current = unsafe { gl_display.create_context(&gl_config, &ctx_attrs) }
        .map_err(|e| format!("gl create_context: {e}"))?;

    let size = window.inner_size();
    let w = NonZeroU32::new(size.width.max(1)).ok_or_else(|| "zero width".to_string())?;
    let h = NonZeroU32::new(size.height.max(1)).ok_or_else(|| "zero height".to_string())?;
    let surf_attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(raw_handle, w, h);
    // SAFETY: `raw_handle` is valid and matches `gl_config`.
    let gl_surface = unsafe { gl_display.create_window_surface(&gl_config, &surf_attrs) }
        .map_err(|e| format!("gl create_window_surface: {e}"))?;

    let gl_context = not_current
        .make_current(&gl_surface)
        .map_err(|e| format!("gl make_current: {e}"))?;

    // SAFETY: `gl_context` is current on this thread.
    let gl = Arc::new(unsafe {
        glow::Context::from_loader_function_cstr(|name| gl_display.get_proc_address(name))
    });

    let transparent = opts.transparent && gl_config.alpha_size() > 0;
    Ok(GlWindowSurface {
        window,
        gl_surface,
        gl_context,
        gl,
        transparent,
        unified_titlebar: cfg!(target_os = "macos") && opts.unified_titlebar,
    })
}

/// Clear the OpenGL color buffer with the given RGBA float color.
pub fn clear_framebuffer(gl: &glow::Context, r: f32, g: f32, b: f32, a: f32) {
    use glow::HasContext;
    // SAFETY: Caller holds the current GL context on the main thread before painting egui.
    unsafe {
        gl.clear_color(r, g, b, a);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
}
