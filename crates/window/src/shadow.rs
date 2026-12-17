//! A shadow and rounded corners around a root window whose frame the app draws ([`crate::policy::Frame::Integrated`]),
//! on Wayland.
//!
//! A compositor draws no shadow around a window without decorations and leaves its corners square, so the window looks
//! flat and its edge is hard to see. [`FrameShadow`] asks winit for a band around the surface that the compositor
//! treats as shadow, not window (`xdg_surface` window geometry): snapping, tiling and maximizing still go by the
//! visible edge. Each frame, the app's UI is laid out inside the band ([`FrameShadow::input`]), and
//! [`FrameShadow::paint`] has the renderer round the window's corners and draw the shadow behind it
//! (`ViewportCommand::WindowFrame`); a press in the band starts a resize from that edge or corner. winit drops the band
//! while the window is maximized, fullscreen or tiled, and the UI then fills the window again, square.
//!
//! The window has to be transparent ([`transparent`]) and the app's clear colour fully transparent, or the band shows
//! as a solid strip. X11 and other systems have no band: [`FrameShadow::attach`] returns `None` there. The shadow is
//! the caller's (a theme's); [`band_for`] sizes the band to hold it.

use egui::epaint::Shadow;
use egui::viewport::ResizeDirection;
use egui::{
    Color32, Context, CornerRadius, CursorIcon, Id, LayerId, Order, Painter, Pos2, RawInput, Rect, Stroke, StrokeKind, ViewportCommand, WindowFrame,
};
use std::sync::{Arc, Weak};
use winit::platform::wayland::WindowExtWayland;
use winit::window::Window;

/// The shadow band of the root window: see the [module docs](self).
#[derive(Clone)]
pub struct FrameShadow {
    window: Weak<Window>,
}

impl FrameShadow {
    /// Asks for a band `band` logical pixels wide ([`band_for`]) on `window` (the root window, from eframe's
    /// `CreationContext::winit_window`). `None` where the window has no band: anything but a Wayland window.
    pub fn attach(window: &Arc<Window>, band: u32) -> Option<Self> {
        window.xdg_toplevel()?;
        window.set_client_inset(band);
        Some(Self { window: Arc::downgrade(window) })
    }

    /// Changes the band's width (a theme with another shadow).
    pub fn set_band(&self, band: u32) {
        if let Some(window) = self.window.upgrade() {
            window.set_client_inset(band);
        }
    }

    /// The band in effect, in points of `ctx` (0 while maximized, fullscreen or tiled).
    pub fn band(&self, ctx: &Context) -> f32 {
        let logical = self.window.upgrade().map_or(0, |window| window.client_inset());
        logical as f32 / ctx.zoom_factor().max(f32::EPSILON)
    }

    /// Before each frame, from eframe's `App::raw_input_hook`: lays the UI out inside the band.
    pub fn input(&self, ctx: &Context, raw: &mut RawInput) {
        let band = self.band(ctx);
        if let Some(screen) = raw.screen_rect.as_mut() {
            *screen = content_rect(*screen, band);
        }
    }

    /// Each root pass, before the app's UI: has the renderer round the window's corners to `radius` and draw `shadow`
    /// behind it, paints `fill` (the app's background, opaque) under the whole UI, so the app looks as it does without
    /// a band, and `edge` (the window's outline) over it, so the edge shows on a dark desktop; and starts a resize when
    /// the band is pressed.
    pub fn paint(&self, ctx: &Context, shadow: Shadow, radius: CornerRadius, fill: Color32, edge: Option<Stroke>) {
        let band = self.band(ctx);
        let content = ctx.content_rect();
        // A maximized or tiled window fills its space to the corners, with no shadow.
        set_window_frame(ctx, (band > 0.0).then_some(WindowFrame { rect: content, corner_radius: radius, shadow }));
        if band <= 0.0 {
            return;
        }
        let surface = content.expand(band);
        // Under the app's panels: added to the background layer before them.
        Painter::new(ctx.clone(), LayerId::background(), content).rect_filled(content, radius, fill.to_opaque());
        // The outline goes over the UI, whose panels reach the window's edge: in a layer above the app's own.
        if let Some(edge) = edge {
            let over = Painter::new(ctx.clone(), LayerId::new(Order::Foreground, Id::unique("craft_window_frame_edge")), surface);
            over.rect_stroke(content, radius, edge, StrokeKind::Inside);
        }

        let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else { return };
        let Some(direction) = band_edge(pos, content, band) else { return };
        ctx.set_cursor_icon(cursor(direction));
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

/// Hands the renderer `frame` (`ViewportCommand::WindowFrame`) when it changes.
fn set_window_frame(ctx: &Context, frame: Option<WindowFrame>) {
    let id = Id::unique("craft_window_frame");
    let last = ctx.data(|data| data.get_temp::<Option<WindowFrame>>(id));
    if last != Some(frame) {
        ctx.data_mut(|data| data.insert_temp(id, frame));
        ctx.send_viewport_cmd(ViewportCommand::WindowFrame(frame));
    }
}

/// The band, in logical pixels, that holds `shadow` around a window: its blur and spread past the edge, plus its
/// offset. At least one pixel, so the band is also where a resize starts.
pub fn band_for(shadow: &Shadow) -> u32 {
    let offset = shadow.offset[0].unsigned_abs().max(shadow.offset[1].unsigned_abs());
    (u32::from(shadow.blur).div_ceil(2) + u32::from(shadow.spread) + u32::from(offset)).max(1)
}

/// Makes the root window's surface transparent, for the band around an app-drawn frame on Linux.
pub fn transparent(builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
    builder.with_transparent(true)
}

/// The UI's area on a `surface` with a `band` around it.
fn content_rect(surface: Rect, band: f32) -> Rect {
    if band <= 0.0 || surface.width() <= 2.0 * band || surface.height() <= 2.0 * band {
        return surface;
    }
    surface.shrink(band)
}

/// The edge or corner a press at `pos` resizes from: outside `content`, within `band` of it. Within `band` of a corner,
/// along either edge, it is the corner.
fn band_edge(pos: Pos2, content: Rect, band: f32) -> Option<ResizeDirection> {
    if content.contains(pos) || !content.expand(band).contains(pos) {
        return None;
    }
    let left = pos.x < content.left() + band;
    let right = pos.x > content.right() - band;
    let top = pos.y < content.top() + band;
    let bottom = pos.y > content.bottom() - band;
    Some(if top && left {
        ResizeDirection::NorthWest
    } else if top && right {
        ResizeDirection::NorthEast
    } else if bottom && left {
        ResizeDirection::SouthWest
    } else if bottom && right {
        ResizeDirection::SouthEast
    } else if pos.y < content.top() {
        ResizeDirection::North
    } else if pos.y > content.bottom() {
        ResizeDirection::South
    } else if pos.x < content.left() {
        ResizeDirection::West
    } else {
        ResizeDirection::East
    })
}

fn cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
    }
}

#[cfg(test)]
mod tests {
    use super::{band_edge, band_for, content_rect};
    use egui::epaint::Shadow;
    use egui::viewport::ResizeDirection::*;
    use egui::{Color32, Rect, pos2, vec2};

    const BAND: f32 = 12.0;

    fn surface() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(800.0, 600.0))
    }

    #[test]
    fn the_band_holds_the_whole_shadow() {
        let soft = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::BLACK };
        let wide = Shadow { spread: 4, ..soft };
        let left = Shadow { offset: [-12, 0], ..soft };
        // The shadow reaches half its blur past the edge, plus its spread and offset.
        assert!(band_for(&soft) as f32 >= f32::from(soft.blur) / 2.0 + 10.0);
        assert!(band_for(&wide) > band_for(&soft), "a spread widens the band");
        assert!(band_for(&left) > band_for(&soft), "an offset either way counts");
        assert!(band_for(&Shadow::NONE) >= 1, "a flat theme still has an edge to resize from");
    }

    #[test]
    fn the_ui_sits_inside_the_band_and_fills_the_window_without_one() {
        let content = content_rect(surface(), BAND);
        assert!(surface().contains_rect(content) && content.width() < surface().width());
        assert_eq!(content_rect(surface(), 0.0), surface(), "maximized or tiled: no band");
        let tiny = Rect::from_min_max(pos2(0.0, 0.0), pos2(10.0, 10.0));
        assert_eq!(content_rect(tiny, BAND), tiny, "a window smaller than its band keeps its whole surface");
    }

    #[test]
    fn a_press_in_the_band_resizes_from_the_nearest_edge_or_corner() {
        let content = content_rect(surface(), BAND);
        let mid = content.center();
        assert_eq!(band_edge(mid, content, BAND), None, "inside the window is the app's");
        assert_eq!(band_edge(pos2(-50.0, mid.y), content, BAND), None, "past the band is not the window's");
        assert_eq!(band_edge(pos2(mid.x, content.top() - 4.0), content, BAND), Some(North));
        assert_eq!(band_edge(pos2(mid.x, content.bottom() + 4.0), content, BAND), Some(South));
        assert_eq!(band_edge(pos2(content.left() - 4.0, mid.y), content, BAND), Some(West));
        assert_eq!(band_edge(pos2(content.right() + 4.0, mid.y), content, BAND), Some(East));
        assert_eq!(band_edge(content.left_top() - vec2(4.0, 4.0), content, BAND), Some(NorthWest));
        // Along the top edge, close to the right corner, still the corner.
        assert_eq!(band_edge(pos2(content.right() - 5.0, content.top() - 4.0), content, BAND), Some(NorthEast));
        assert_eq!(band_edge(content.right_bottom() + vec2(4.0, 4.0), content, BAND), Some(SouthEast));
        assert_eq!(band_edge(pos2(content.left() - 4.0, content.bottom() - 5.0), content, BAND), Some(SouthWest));
    }
}
