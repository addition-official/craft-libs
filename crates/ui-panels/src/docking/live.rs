//! Live dragging ([`DockConfig::live_drag`](super::DockConfig::live_drag)): the dragged unit moves itself and the dock
//! shows the layout a drop would make, instead of a ghost marking where it would land.
//!
//! While a live drag runs, a dock area shows one of three things ([`LiveShown`]): the unit lifted out of the layout
//! and following the pointer ([`lift`]), the layout after the drop on the spot under the pointer, or the layout as it
//! was where a release leaves the unit in its place. The spots are those of the layout without the unit, so the
//! preview does not move the spot it shows. A release makes exactly the drop that was shown ([`LiveShown::drop`]):
//! the drop target reads the shown value, and never works the drop out again.

use super::drop::{DockDrag, moving_panels, on_unit, spot_action, to_target};
use super::{DockSpot, DragUnit, GroupDrag, PanelDrag};
use crate::runtime::drag;
use craft_behavior::dock::{Action, DockEdge, Floating, Layout, Permissions, Target};
use egui::{Context, Id, Pos2, Rect, Vec2};
use std::hash::Hash;

/// A tab or group drag running over a dock area, as a live drag reads it ([`running`]).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Running<P> {
    /// What the drag moves.
    pub unit: DragUnit<P>,
    /// The pointer, in the area's layer space.
    pub at: Pos2,
    /// The size of the unit where the drag started ([`DockDrag::source`]).
    pub source: Option<Vec2>,
    /// The size of the icons a drag out of a collapsed column started on ([`DockDrag::strip`]).
    pub strip: Option<Vec2>,
    /// The drag moves a floating window by its title row ([`DockDrag::title_row`]).
    pub title_row: bool,
    /// Where the press that started the drag was, while the button is held: the point grabbed. The pointer has
    /// often travelled far from it by the first pass that sees the drag.
    pub pressed: Option<Pos2>,
    /// The session has no pointer in this pass, and `at` is the one the caller saw last: nothing should change.
    pub pointerless: bool,
}

/// The tab or group drag that started in the dock area `dock` and runs now, over `layout`: `None` for a drag that
/// started elsewhere (another dock, a host's own source), and for one whose unit is not in `layout`. A pass in which the
/// session has no pointer (the pointer just left the window) gives `at`, the pointer the caller saw last, with
/// [`Running::pointerless`]; with no such `at` it gives `None` too.
pub fn running<P: Clone + Eq + Hash + Send + Sync + 'static>(ctx: &Context, dock: Id, layout: &Layout<P>, at: Option<Pos2>) -> Option<Running<P>> {
    let ours = |started: Option<super::drop::Arrangement>| started.is_some_and(|started| started.dock == dock);
    let pressed = ctx.input(|input| input.pointer.press_origin());
    let pointer = |drag_at: Option<Pos2>| drag_at.map(|now| (now, false)).or(at.map(|last| (last, true)));
    if let Some(drag) = drag::active::<GroupDrag<P>>(ctx).filter(|drag| ours(drag.started)) {
        let (at, pointerless) = pointer(drag::dragging::<GroupDrag<P>>(ctx).map(|(_, at)| at))?;
        let unit = drag.unit(layout)?;
        return Some(Running { unit, at, source: drag.source, strip: drag.strip, title_row: drag.title_row, pressed, pointerless });
    }
    let drag = drag::active::<PanelDrag>(ctx).filter(|drag| ours(drag.started))?;
    let (at, pointerless) = pointer(drag::dragging::<PanelDrag>(ctx).map(|(_, at)| at))?;
    let unit = drag.unit(layout)?;
    Some(Running { unit, at, source: drag.source, strip: None, title_row: false, pressed, pointerless })
}

/// The tab or group drag that started in the dock area `dock` and ended in the frame before at a release no target
/// took (outside the window), as a pointerless [`Running`] at `at`, the pointer the caller saw last: the pass in which
/// the drop it showed lands shows what the drag showed, not the layout without it. `layer` places the release.
pub fn ended_untaken<P: Clone + Eq + Hash + Send + Sync + 'static>(
    ctx: &Context,
    dock: Id,
    layout: &Layout<P>,
    layer: egui::LayerId,
    at: Option<Pos2>,
) -> Option<Running<P>> {
    let at = at?;
    let ours = |started: Option<super::drop::Arrangement>| started.is_some_and(|started| started.dock == dock);
    if let Some(end) = drag::ended_with::<GroupDrag<P>>(ctx, layer).filter(|end| end.op.is_none() && ours(end.payload.started)) {
        let drag = end.payload;
        let unit = drag.unit(layout)?;
        return Some(Running { unit, at, source: drag.source, strip: drag.strip, title_row: drag.title_row, pressed: None, pointerless: true });
    }
    let end = drag::ended_with::<PanelDrag>(ctx, layer).filter(|end| end.op.is_none() && ours(end.payload.started))?;
    let unit = end.payload.unit(layout)?;
    Some(Running { unit, at, source: end.payload.source, strip: None, title_row: false, pressed: None, pointerless: true })
}

/// What a dock area shows for a running live drag, and so what a release makes.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum LiveShown<P> {
    /// The unit follows the pointer at `rect`, lifted out of the layout. A release floats it there with `float`; with
    /// none (the unit may not float there) a release changes nothing.
    #[non_exhaustive]
    Lifted {
        /// Where the unit shows, in the area's layer space.
        rect: Rect,
        /// The edge a collapsed unit keeps to.
        edge: Option<DockEdge>,
        /// The action a release makes.
        float: Option<Action<P>>,
    },
    /// The pointer is over a spot of the registry `dock` that docks the unit: the dock shows `after`.
    #[non_exhaustive]
    Docked {
        /// The registry of the spot: the area's, or one of its floating windows'.
        dock: Id,
        /// The spot.
        spot: DockSpot<P>,
        /// The action a release makes.
        action: Action<P>,
        /// The layout after it.
        after: Box<Layout<P>>,
    },
    /// The pointer is over a spot that leaves the unit where it was, such as the group it came from: the dock shows
    /// the layout as it is, and a release changes nothing.
    Home,
}

impl<P> LiveShown<P> {
    /// The unit lifted at `rect`, keeping to `edge` when collapsed, which a release floats with `float`.
    pub fn lifted(rect: Rect, edge: Option<DockEdge>, float: Option<Action<P>>) -> Self {
        LiveShown::Lifted { rect, edge, float }
    }

    /// The drop `action` on `spot` of the registry `dock`, which makes `after`.
    pub fn docked(dock: Id, spot: DockSpot<P>, action: Action<P>, after: Layout<P>) -> Self {
        LiveShown::Docked { dock, spot, action, after: Box::new(after) }
    }
}

impl<P: Clone> LiveShown<P> {
    /// The action a release makes that no target takes, outside the window: what was shown, whichever registry showed
    /// it.
    pub fn shown_drop(&self) -> Option<Action<P>> {
        match self {
            LiveShown::Lifted { float, .. } => float.clone(),
            LiveShown::Docked { action, .. } => Some(action.clone()),
            LiveShown::Home => None,
        }
    }

    /// The action a release over the registry `dock` makes: the shown drop when it is that registry's, the float of a
    /// lifted unit over any registry, and nothing over a spot that leaves the unit in place.
    pub fn drop(&self, dock: Id) -> Option<Action<P>> {
        match self {
            LiveShown::Lifted { float, .. } => float.clone(),
            LiveShown::Docked { dock: shown, action, .. } => (*shown == dock).then(|| action.clone()),
            LiveShown::Home => None,
        }
    }
}

/// What a spot gives a live drag ([`spot_shown`]).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum LiveSpot<P> {
    /// A release docks the unit with `action`, which makes `after`.
    #[non_exhaustive]
    Docked {
        /// The action.
        action: Action<P>,
        /// The layout after it.
        after: Box<Layout<P>>,
    },
    /// A release leaves the unit where it was.
    Home,
}

/// What a release of `unit` on `spot` gives in `layout`, the layout with the unit in place, when the spot was laid out
/// without the unit: a drop the model takes that changes the arrangement docks the unit; one that leaves the arrangement
/// as it is, or a spot on the group the unit came from that takes no drop, leaves it home. `None` where the spot takes
/// no drop of the unit, so it stays lifted. A tab insertion's index counts the tabs that stay: the unit's own tabs do not
/// show while it is lifted.
pub fn spot_shown<P: Clone + Eq + Hash>(
    layout: &Layout<P>,
    spot: &DockSpot<P>,
    unit: &DragUnit<P>,
    permissions: &dyn Fn(&P) -> Permissions,
) -> Option<LiveSpot<P>> {
    let Some(action) = spot_action(layout, spot, unit, permissions, true) else {
        return on_unit(layout, spot, unit).then_some(LiveSpot::Home);
    };
    let mut after = layout.clone();
    if after.apply_with_permissions(action.clone(), permissions).is_err() {
        return on_unit(layout, spot, unit).then_some(LiveSpot::Home);
    }
    if after.same_arrangement(layout) {
        return Some(LiveSpot::Home);
    }
    Some(LiveSpot::Docked { action, after: Box::new(after) })
}

/// `layout` without `unit`, as a live drag shows it while the unit is lifted, and the unit as a floating window at
/// `rect`, keeping to `edge` when collapsed: the window the area draws under the pointer. The layout closes up where the
/// unit was, as it would without it. `None` when the unit is not in `layout`.
///
/// The window's id is the one a float of the unit would get, so a release that floats the unit keeps the window.
pub fn lift<P: Clone + Eq + Hash>(layout: &Layout<P>, unit: &DragUnit<P>, rect: Rect, edge: Option<DockEdge>) -> Option<(Layout<P>, Floating<P>)> {
    let lead = unit.lead();
    let mut lifted = layout.clone();
    let whole_window =
        lifted.floating.iter().position(|window| window.contains(lead) && window.panels().all(|panel| moving_panels(layout, unit).contains(panel)));
    let at = match whole_window {
        Some(at) => at,
        None => {
            // A float under every permission: the lift only shows the unit apart, and the release decides what it may do.
            let float = to_target(unit, Target::float_with_edge(valid(rect), edge));
            lifted.apply_with_permissions(float, |_| Permissions::ALL).ok()?;
            lifted.floating.iter().position(|window| window.contains(lead))?
        }
    };
    let mut window = lifted.floating.remove(at);
    window.rect = rect;
    window.edge = edge.filter(|_| window.column.iconic);
    Some((lifted, window))
}

/// The action a release of the lifted `unit` at `rect` makes, keeping to `edge` when collapsed: a move of the floating
/// window the unit is the whole of, else a float there when `floats` (`DockConfig::float_on_empty_drop`); `None` where
/// the unit may not float, or the model or the permissions refuse it.
pub fn lifted_drop<P: Clone + Eq + Hash>(
    layout: &Layout<P>,
    unit: &DragUnit<P>,
    (rect, edge): (Rect, Option<DockEdge>),
    floats: bool,
    permissions: &dyn Fn(&P) -> Permissions,
) -> Option<Action<P>> {
    let lead = unit.lead();
    let moved = moving_panels(layout, unit);
    let whole_window = layout.floating.iter().any(|window| window.contains(lead) && window.panels().all(|panel| moved.contains(panel)));
    let action = if whole_window {
        Action::move_floating_with_edge(lead.clone(), rect, edge)
    } else {
        if !floats || !moved.iter().all(|panel| permissions(panel).floatable) {
            return None;
        }
        match unit {
            DragUnit::Panel(panel) if edge.is_none() => Action::float(panel.clone(), rect),
            _ => to_target(unit, Target::float_with_edge(rect, edge)),
        }
    };
    let mut copy = layout.clone();
    (moved.iter().all(|panel| permissions(panel).movable) && copy.apply_with_permissions(action.clone(), permissions).is_ok()).then_some(action)
}

/// The panels `unit` moves in `layout`.
pub fn moving<P: Clone + Eq + Hash>(layout: &Layout<P>, unit: &DragUnit<P>) -> Vec<P> {
    moving_panels(layout, unit)
}

/// Where the lifted unit of `size` shows with the pointer at `at`: the point grabbed, `grab` of the way across its rect
/// from its top-left corner, stays under the pointer, inside `area` where the unit fits.
pub fn lifted_rect(at: egui::Pos2, grab: Vec2, size: Vec2, area: Rect) -> Rect {
    let min = at - grab * size;
    let min = min.min(area.max - size).max(area.min);
    Rect::from_min_size(min, size)
}

/// `rect`, or a unit rect where it has no area, for the model's check of a float's rect: the lift moves the window to
/// its real rect after.
fn valid(rect: Rect) -> Rect {
    if rect.is_finite() && rect.is_positive() { rect } else { Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.0)) }
}
