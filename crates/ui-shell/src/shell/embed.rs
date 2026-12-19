//! The hooks an app with its own eframe `App` calls to host the runtime: [`install`] once, then [`before_input`] and
//! [`logic`] each frame and [`before_ui`] each pass, in that order. `app::run`'s driver is such an app and calls the
//! same hooks. What the app calls where, and what the install takes over, is in docs/craft-framework.md section 2.2.
//!
//! The window's keys that no component took (an Escape while nothing has framework focus) are read with
//! [`crate::runtime::keys::with_window_intents`], last in the app's UI.

use crate::fonts::{Stack, UiFonts};
#[cfg(not(target_arch = "wasm32"))]
use crate::runtime::egui::memory;
use crate::runtime::frame::{FrameInput, FrameOutput, set_input, take_output};
use crate::runtime::windows;
use crate::runtime::{InstallError, InstallSpec};
use egui::Context;

/// What the app decides when the root window is asked to close.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CloseDecision {
    /// The window may close; the platform quit takes it from there.
    #[default]
    Close,
    /// The window stays open, brought forward, while the app asks (for example about unsaved documents) and closes
    /// it with `WindowAction::Close` once the answer allows.
    Hold,
}

/// Installs the runtime on `ctx`, then `fonts`. Call it once, when the app is created (eframe's `CreationContext`).
/// Returns the installed font stack; an error when the context has the runtime already or `spec` replaces one style
/// key twice. An app that installs its fonts again later (a language change) calls [`UiFonts::install`] itself.
pub fn install(ctx: &Context, spec: InstallSpec, fonts: &UiFonts<'_>) -> Result<Stack, InstallError> {
    crate::install(ctx, spec)?;
    Ok(fonts.install(ctx))
}

/// Before each frame, from eframe's `App::raw_input_hook`: hands `app` what the runtime accumulated since the last
/// frame (fired commands, announcements, the chrome toggle) and gives the coming passes the input `app` returns
/// (the root env, the command states, the host's services). The app reads the output first, so the input it returns
/// already reflects it.
pub fn before_input(ctx: &Context, app: impl FnOnce(FrameOutput) -> FrameInput) {
    let input = app(take_output(ctx));
    set_input(ctx, input);
}

/// Each frame, from eframe's `App::logic`, after the app's own logic: runs the root window's close path. When the
/// root window was asked to close and no modal layer refuses it, `close_requested` decides; then the platform quit
/// takes the close where the platform has one. eframe runs `logic` while the window is minimized or hidden too, so
/// the close path runs there and nowhere else.
pub fn logic(ctx: &Context, close_requested: impl FnOnce() -> CloseDecision) {
    if windows::root_close_requested(ctx) && close_requested() == CloseDecision::Hold {
        windows::hold_close(ctx);
    }
    windows::logic(ctx);
}

/// Each pass of the root window, from eframe's `App::ui`, before the app's UI: hands the runtime the root's native
/// window (`window`, eframe's `Frame`) where the runtime drives it (Windows), and fits the root window to its monitor
/// once the monitor is known. Native only: in the browser the page owns the canvas's size and there is no native
/// window.
#[cfg(not(target_arch = "wasm32"))]
pub fn before_ui(ctx: &Context, window: &impl raw_window_handle::HasWindowHandle) {
    #[cfg(windows)]
    windows::route_root(ctx, || craft_window::native::NativeWindow::of_handle(window));
    #[cfg(not(windows))]
    let _ = window;
    fit_once(ctx);
}

#[cfg(all(feature = "frame-shadow", any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
pub use frame_shadow::{attach_frame_shadow, attach_window_shadow};

/// The theme's window shadow around each window whose title bar the app draws, on Wayland (`craft_window::shadow`).
/// Every window keeps its own; a plugin lays each window's UI out inside its band and paints its frame, in that
/// window's own passes.
#[cfg(all(feature = "frame-shadow", any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
mod frame_shadow {
    use craft_window::shadow::{FrameShadow, band_for};
    use egui::{Context, Id, RawInput, Shadow, Ui, ViewportId};
    use std::collections::HashMap;
    use std::sync::{Arc, Weak};

    /// A window's shadow, and the band it was last given.
    #[derive(Clone)]
    struct Attached {
        frame: FrameShadow,
        band: u32,
    }

    /// The shadows, by the window each is around.
    #[derive(Clone, Default)]
    struct Shadows(HashMap<ViewportId, Attached>);

    fn id() -> Id {
        Id::unique("craft_ui_shell_frame_shadows")
    }

    fn attached(ctx: &Context, viewport: ViewportId) -> Option<Attached> {
        ctx.data(|data| data.get_temp::<Shadows>(id()).and_then(|shadows| shadows.0.get(&viewport).cloned()))
    }

    fn update(ctx: &Context, change: impl FnOnce(&mut HashMap<ViewportId, Attached>)) {
        ctx.data_mut(|data| change(&mut data.get_temp_mut_or_default::<Shadows>(id()).0));
    }

    /// The theme's shadow for a window: a floating window's, as the running root theme gives it.
    fn theme_shadow(ctx: &Context) -> Shadow {
        crate::style::app_window_surface(ctx).shadow.unwrap_or(Shadow::NONE)
    }

    /// Once, when the app is created and its root window has no system frame (`Frame::Integrated`): asks for a band
    /// around `window` (eframe's `CreationContext::winit_window`) that holds the theme's window shadow. Returns whether
    /// the window has one: only a Wayland window does. See [`attach_window_shadow`], which this is for the root window.
    pub fn attach_frame_shadow(ctx: &Context, window: &Arc<winit::window::Window>) -> bool {
        attach_window_shadow(ctx, ViewportId::ROOT, Arc::downgrade(window))
    }

    /// Once for each window that has no system frame, when it is created (eframe's `ViewportHooks::window_attached`
    /// hands over `viewport` and its `window`): asks for a band around the window that holds the
    /// theme's window shadow. Returns whether the window has one: only a Wayland window does. The window must be
    /// transparent (`craft_window::shadow::transparent`) and the app's clear colour fully transparent. From then on,
    /// each of the window's passes lays its UI out inside the band and draws the shadow, rounded corners and edge;
    /// once the window closes, its shadow is forgotten.
    pub fn attach_window_shadow(ctx: &Context, viewport: ViewportId, window: Weak<winit::window::Window>) -> bool {
        let band = band_for(&theme_shadow(ctx));
        let Some(frame) = FrameShadow::attach_weak(window, band) else { return false };
        let first = ctx.data(|data| data.get_temp::<Shadows>(id()).is_none());
        update(ctx, |shadows| {
            shadows.insert(viewport, Attached { frame, band });
        });
        if first {
            ctx.add_plugin(Plugin);
        }
        true
    }

    /// Lays each window's UI out inside its band, and paints its frame.
    struct Plugin;

    impl egui::Plugin for Plugin {
        fn debug_name(&self) -> &'static str {
            "craft_ui_shell_frame_shadow"
        }

        fn input_hook(&mut self, ctx: &Context, raw: &mut RawInput) {
            if let Some(attached) = attached(ctx, raw.viewport_id) {
                attached.frame.input(ctx, raw);
            }
        }

        fn on_begin_pass(&mut self, ui: &mut Ui) {
            paint(ui.ctx());
        }
    }

    /// In a window's pass: has the renderer draw the theme's shadow behind the window and round its corners to the
    /// theme's window radius, paints the window's edge over the app's UI, and follows a theme whose shadow needs
    /// another band. A closed window's shadow is forgotten.
    fn paint(ctx: &Context) {
        let viewport = ctx.viewport_id();
        let Some(attached) = attached(ctx, viewport) else { return };
        if !attached.frame.is_open() {
            update(ctx, |shadows| {
                shadows.remove(&viewport);
            });
            return;
        }
        let style = crate::style::app_window_surface(ctx);
        let shadow = style.shadow.unwrap_or(Shadow::NONE);
        let band = band_for(&shadow);
        if band != attached.band {
            attached.frame.set_band(band);
            update(ctx, |shadows| {
                shadows.insert(viewport, Attached { band, ..attached.clone() });
            });
        }
        let edge = match style.edge {
            crate::style::SurfaceEdge::Border(stroke) => Some(stroke),
            _ => None,
        };
        attached.frame.paint(ctx, shadow, style.radius, style.fill, edge);
    }
}

/// Whether the fit has run for this context.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Fitted(bool);

/// Runs [`fit_first`] from the first passes until its monitor is known, then never again for this context.
#[cfg(not(target_arch = "wasm32"))]
fn fit_once(ctx: &Context) {
    if memory::with::<Fitted, _>(ctx, |fitted| fitted.0) {
        return;
    }
    if fit_first(ctx) {
        memory::with::<Fitted, _>(ctx, |fitted| fitted.0 = true);
    }
}

/// Maximizes the root window, once its monitor is known, when it is larger than the monitor's usable area (Photoshop
/// opens maximized on a small display). Never on macOS, which keeps new windows inside the screen's visible frame
/// itself, and never for a window that is already maximized or in full screen. Returns whether the monitor was
/// known, which is when the fit has run.
#[cfg(not(target_arch = "wasm32"))]
fn fit_first(ctx: &Context) -> bool {
    use crate::runtime::windows::{WindowAction, WindowHost};
    use craft_host::target::{Os, WindowState};
    use craft_window::desktop::fits;
    use egui::ViewportId;
    let host = WindowHost::of(ctx);
    let monitor = ctx.input(|input| input.viewport().monitor_size);
    let (Some(facts), Some(monitor)) = (host.facts(ViewportId::ROOT), monitor) else { return false };
    let outer = facts.outer.unwrap_or(facts.inner);
    if windows::os_of(ctx) != Os::Mac
        && facts.state == WindowState::Normal
        && monitor.is_finite()
        && outer.is_finite()
        && !fits(outer.size(), monitor)
    {
        host.act(ViewportId::ROOT, WindowAction::SetMaximized(true));
    }
    true
}
