//! A shadow and rounded corners around a window whose frame the app draws ([`crate::policy::Frame::Integrated`]), on
//! Wayland. Each window has its own: an app with several windows attaches one to each.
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
    Color32, Context, CornerRadius, CursorIcon, Event, Id, LayerId, Order, Painter, PointerButton, Pos2, RawInput, Rect, Stroke, StrokeKind,
    ViewportCommand, WindowFrame,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use winit::platform::wayland::WindowExtWayland;
use winit::window::Window;

/// The shadow band of one window: see the [module docs](self).
#[derive(Clone)]
pub struct FrameShadow {
    window: Weak<Window>,
    /// Where the frame last handed to this window's renderer is kept: one for each attach, so a window opened again
    /// (a new window of the same viewport) is handed its frame again.
    sent: Id,
}

impl FrameShadow {
    /// Asks for a band `band` logical pixels wide ([`band_for`]) on `window` (the root window from eframe's
    /// `CreationContext::winit_window`, or another window when it is attached). `None` where the window has no band:
    /// anything but a Wayland window.
    pub fn attach(window: &Arc<Window>, band: u32) -> Option<Self> {
        Self::attach_weak(Arc::downgrade(window), band)
    }

    /// [`attach`](Self::attach) for a window held weakly, as eframe hands one over
    /// (`ViewportHooks::window_attached`). `None` also when the window has already closed.
    pub fn attach_weak(window: Weak<Window>, band: u32) -> Option<Self> {
        let open = window.upgrade()?;
        open.xdg_toplevel()?;
        open.set_client_inset(band);
        static ATTACHED: AtomicU64 = AtomicU64::new(0);
        let sent = Id::unique("craft_window_frame").with(ATTACHED.fetch_add(1, Ordering::Relaxed));
        Some(Self { window, sent })
    }

    /// Changes the band's width (a theme with another shadow).
    pub fn set_band(&self, band: u32) {
        if let Some(window) = self.window.upgrade() {
            window.set_client_inset(band);
        }
    }

    /// Whether the window is still open: a closed window's shadow can be forgotten.
    pub fn is_open(&self) -> bool {
        self.window.strong_count() > 0
    }

    /// The band in effect, in points of `ctx` (0 while maximized, fullscreen or tiled).
    pub fn band(&self, ctx: &Context) -> f32 {
        let logical = self.window.upgrade().map_or(0, |window| window.client_inset());
        logical as f32 / ctx.zoom_factor().max(f32::EPSILON)
    }

    /// Before each of the window's passes, with its raw input: lays the UI out inside the band.
    pub fn input(&self, ctx: &Context, raw: &mut RawInput) {
        let band = self.band(ctx);
        if let Some(screen) = raw.screen_rect.as_mut() {
            *screen = content_rect(*screen, band);
        }
    }

    /// Each of the window's passes, before the app's UI: has the renderer round the window's corners to `radius` and draw `shadow`
    /// behind it, paints `fill` (the app's background, opaque) under the whole UI, so the app looks as it does without
    /// a band, and `edge` (the window's outline) over it, so the edge shows on a dark desktop; and starts a resize when
    /// the band is pressed.
    pub fn paint(&self, ctx: &Context, shadow: Shadow, radius: CornerRadius, fill: Color32, edge: Option<Stroke>) {
        paint_frame(ctx, self.sent, self.band(ctx), shadow, radius, fill, edge);
    }
}

/// [`FrameShadow::paint`] for a window whose band is `band` points wide, in the pass of that window; `sent` is where
/// the frame last handed to it is kept.
fn paint_frame(ctx: &Context, sent: Id, band: f32, shadow: Shadow, radius: CornerRadius, fill: Color32, edge: Option<Stroke>) {
    let content = ctx.content_rect();
    // A maximized or tiled window fills its space to the corners, with no shadow.
    set_window_frame(ctx, sent, (band > 0.0).then_some(WindowFrame { rect: content, corner_radius: radius, shadow }));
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

    // The cursor follows where the pointer is now.
    if let Some(direction) = ctx.input(|i| i.pointer.latest_pos()).and_then(|pos| band_edge(pos, content, band)) {
        ctx.set_cursor_icon(cursor(direction));
    }
    // A resize goes by where the button went down: a quick drag can move the pointer in or out of the band in the
    // same pass as the press.
    if let Some(direction) = primary_press(ctx).and_then(|pos| band_edge(pos, content, band)) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

/// Where the primary button went down in this pass, if it did.
fn primary_press(ctx: &Context) -> Option<Pos2> {
    ctx.input(|i| {
        i.events.iter().find_map(|event| match event {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } => Some(*pos),
            _ => None,
        })
    })
}

/// Hands the renderer of the window in this pass `frame` (`ViewportCommand::WindowFrame`) when it differs from the one
/// kept at `sent`. Each window keeps its own, so one window's frame never hides another's change, and a window opened
/// again starts with none.
fn set_window_frame(ctx: &Context, sent: Id, frame: Option<WindowFrame>) {
    let last = ctx.data(|data| data.get_temp::<Option<WindowFrame>>(sent));
    if last != Some(frame) {
        ctx.data_mut(|data| data.insert_temp(sent, frame));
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
    use super::{band_edge, band_for, content_rect, paint_frame};
    use egui::epaint::Shadow;
    use egui::viewport::ResizeDirection::*;
    use egui::{Color32, Context, CornerRadius, Id, RawInput, Rect, ViewportCommand, ViewportId, WindowFrame, pos2, vec2};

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

    /// One pass of the window `viewport` with a band `band` points wide: the frames its renderer was handed.
    fn frames_sent(ctx: &Context, viewport: ViewportId, sent: Id, band: f32) -> Vec<Option<WindowFrame>> {
        let mut raw = RawInput { viewport_id: viewport, screen_rect: Some(surface()), ..Default::default() };
        raw.viewports.insert(viewport, egui::ViewportInfo::default());
        let shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::BLACK };
        let output = ctx.run_ui(raw, |ui| paint_frame(ui.ctx(), sent, band, shadow, CornerRadius::same(8), Color32::WHITE, None));
        let frames = output
            .viewport_output
            .get(&viewport)
            .map(|out| {
                out.commands
                    .iter()
                    .filter_map(|command| if let ViewportCommand::WindowFrame(frame) = command { Some(*frame) } else { None })
                    .collect()
            })
            .unwrap_or_default();
        output.drop_without_applying_deltas();
        frames
    }

    /// One pass of the root window with a band, with `events`: the resizes it started.
    fn resizes_started(events: Vec<egui::Event>) -> Vec<egui::viewport::ResizeDirection> {
        let ctx = Context::default();
        let content = content_rect(surface(), BAND);
        let mut raw = RawInput { screen_rect: Some(content), events, ..Default::default() };
        raw.viewports.insert(ViewportId::ROOT, egui::ViewportInfo::default());
        let shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::BLACK };
        let output = ctx.run_ui(raw, |ui| paint_frame(ui.ctx(), Id::unique("resize"), BAND, shadow, CornerRadius::same(8), Color32::WHITE, None));
        let resizes = output
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|out| {
                out.commands
                    .iter()
                    .filter_map(|command| if let ViewportCommand::BeginResize(direction) = command { Some(*direction) } else { None })
                    .collect()
            })
            .unwrap_or_default();
        output.drop_without_applying_deltas();
        resizes
    }

    /// A press at `from` and, in the same pass, the pointer already at `to`.
    fn quick_drag(from: egui::Pos2, to: egui::Pos2) -> Vec<egui::Event> {
        let press = egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE };
        vec![egui::Event::PointerMoved(from), press, egui::Event::PointerMoved(to)]
    }

    #[test]
    fn a_resize_goes_by_where_the_press_was_not_where_the_pointer_went() {
        let content = content_rect(surface(), BAND);
        let in_band = content.right_bottom() + vec2(5.0, 5.0);
        let inside = content.right_bottom() - vec2(150.0, 110.0);
        // A quick inward drag from the band: the pointer is inside the window by the end of the pass.
        assert_eq!(resizes_started(quick_drag(in_band, inside)), vec![SouthEast], "a press in the band resizes");
        // A quick outward drag from inside: the pointer is in the band by the end of the pass.
        let near_edge = content.right_bottom() - vec2(5.0, 5.0);
        assert!(resizes_started(quick_drag(near_edge, in_band)).is_empty(), "a press inside the window does not resize");
        // Without a press, the pointer over the band starts nothing.
        assert!(resizes_started(vec![egui::Event::PointerMoved(in_band)]).is_empty());
    }

    #[test]
    fn each_window_keeps_its_own_frame() {
        let ctx = Context::default();
        let other = ViewportId::from_hash_of("document");
        let (root_sent, other_sent) = (Id::unique("root"), Id::unique("other"));
        assert_eq!(frames_sent(&ctx, ViewportId::ROOT, root_sent, BAND).len(), 1, "the first pass hands the root window its frame");
        let maximized = frames_sent(&ctx, other, other_sent, 0.0);
        assert_eq!(maximized, vec![None], "a maximized window is handed no frame: square, no shadow");
        // The other window's frame doesn't replace the root's: the root's next pass has nothing new to hand over.
        assert!(frames_sent(&ctx, ViewportId::ROOT, root_sent, BAND).is_empty(), "the root window keeps its frame");
        assert!(frames_sent(&ctx, other, other_sent, 0.0).is_empty(), "and the other window keeps its own");
    }

    #[test]
    fn a_window_opened_again_is_handed_its_frame_again() {
        let ctx = Context::default();
        let document = ViewportId::from_hash_of("document");
        assert_eq!(frames_sent(&ctx, document, Id::unique("first window"), BAND).len(), 1);
        // Closed and opened again at the same size: a new window, whose renderer has no frame yet.
        assert_eq!(frames_sent(&ctx, document, Id::unique("second window"), BAND).len(), 1, "the new window gets rounded corners and a shadow");
    }
}
