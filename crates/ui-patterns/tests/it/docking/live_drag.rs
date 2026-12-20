//! Live dragging (`DockConfig::live_drag`): the dragged unit moves itself, the layout closes up where it was, and over a
//! spot the dock shows the layout the drop makes, which a release then makes exactly.

use super::Numbered;
use craft_behavior::Axis;
use craft_behavior::MotionMode;
use craft_behavior::dock::{Action, Column, DockEdge, Floating, Group, Layout, Node, Permissions, SplitSize, Workspace};
use craft_ui::contract::{Bind, BodyCx, Tracked};
use craft_ui::docking::{DockConfig, DockPanels, PanelSpec, PanelSpecs, SourceKind};
use craft_ui::patterns::dock::DockArea;
use craft_ui::runtime::drag::{self, DropMark};
use craft_ui::runtime::frame::take_output;
use craft_ui::testing::pointer::{moved, press, release};
use craft_ui::testing::{Fixture, trial};
use egui::{Event, Key, LayerId, Modifiers, Pos2, Rect, Ui, Vec2};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const ROOM: Vec2 = Vec2::new(1000.0, 640.0);
/// The canvas of the test layouts, which takes no drop.
pub(crate) const CANVAS: usize = 9;
const SLACK: f32 = 1.0;
/// The size of a host's tool strip by the canvas's start edge.
const STRIP: Vec2 = Vec2::new(120.0, 240.0);
/// The panel of a host's tool strip: a floating window that shares no column, as an app keeps it.
const STRIP_PANEL: usize = 11;
/// Where a host's tool strip lies from the canvas's top-left corner.
const STRIP_AT: Vec2 = Vec2::new(2.0, 2.0);

/// Panels named by number; [`CANVAS`] is a canvas.
#[derive(craft_ui::contract::PlainData)]
pub(crate) struct Specs {
    /// Panel 5 shares no column with another group, as a host's tool list may not.
    lone: bool,
}

impl PanelSpecs<usize> for Specs {
    fn spec(&self, panel: &usize) -> PanelSpec {
        let spec = Numbered.spec(panel);
        if *panel == CANVAS { spec.canvas() } else { spec }
    }

    fn permissions(&self, panel: &usize) -> Permissions {
        match *panel {
            CANVAS => Permissions::PROTECTED,
            5 if self.lone => Permissions::ALL.shares_column(false),
            STRIP_PANEL => Permissions::ALL.collapses(false).shares_column(false),
            _ => Permissions::ALL,
        }
    }
}

/// Where each panel's body showed in the last pass: its rect and layer.
type Bodies = Rc<RefCell<Vec<(usize, Rect, LayerId)>>>;
/// The gesture sources the area reported in the last pass.
type Sources = Rc<RefCell<Vec<(SourceKind<usize>, Rect)>>>;
/// The layout a release would make, as the area reported it in the last pass.
type Previewed = Rc<RefCell<Option<Layout<usize>>>>;

struct Panels {
    bodies: Bodies,
}

impl DockPanels<usize> for Panels {
    fn body(&mut self, panel: &usize, ui: &mut Ui, _: &mut BodyCx<'_>) {
        self.bodies.borrow_mut().push((*panel, ui.max_rect(), ui.layer_id()));
    }
}

pub(crate) struct Bed {
    pub(crate) fixture: Fixture,
    pub(crate) workspace: Rc<RefCell<Arc<Workspace<usize>>>>,
    bodies: Bodies,
    sources: Sources,
    previewed: Previewed,
}

/// `[1, 2]` beside `[3]`, under `[4]`.
pub(crate) fn tree() -> Layout<usize> {
    let row = Node::split(Axis::X, SplitSize::Ratio(0.5), Node::tabs(vec![1, 2], 0), Node::tabs(vec![3], 0));
    Layout::new(Some(Node::split(Axis::Y, SplitSize::Ratio(0.3), Node::tabs(vec![4], 0), row)), Vec::new())
}

/// The canvas with a dock on its end side: one column of `[5]` over `[6, 7]`.
pub(crate) fn docked() -> Layout<usize> {
    let column = Column::new(vec![Group::new(vec![5], 0), Group::new(vec![6, 7], 0)]);
    let root = Node::split(Axis::X, SplitSize::Ratio(0.7), Node::tabs(vec![CANVAS], 0), Node::dock(DockEdge::End, vec![column]));
    Layout::new(Some(root), Vec::new())
}

/// The canvas with a dock of `[5]` on its start side and none on its end side.
pub(crate) fn start_dock() -> Layout<usize> {
    let column = Column::new(vec![Group::new(vec![5], 0), Group::new(vec![6], 0)]);
    let root = Node::split(Axis::X, SplitSize::Ratio(0.3), Node::dock(DockEdge::Start, vec![column]), Node::tabs(vec![CANVAS], 0));
    Layout::new(Some(root), Vec::new())
}

/// [`docked`] with a floating window of `[8]` over the canvas.
pub(crate) fn with_window() -> Layout<usize> {
    let mut layout = docked();
    layout.floating.push(Floating::single(40, vec![8], 0, Rect::from_min_size(Pos2::new(120.0, 160.0), Vec2::new(240.0, 200.0))));
    layout
}

pub(crate) fn bed(layout: Layout<usize>, config: DockConfig) -> Bed {
    bed_in(layout, config, MotionMode::Full)
}

pub(crate) fn bed_in(layout: Layout<usize>, config: DockConfig, motion: MotionMode) -> Bed {
    bed_with(layout, config, motion, false)
}

/// A bed whose area shows on an egui layer of its own above the window's base, as an app shows its dock inside a
/// layer, when `layered`.
pub(crate) fn bed_with(layout: Layout<usize>, config: DockConfig, motion: MotionMode, layered: bool) -> Bed {
    bed_of(layout, config, motion, layered, Specs { lone: false }, false)
}

/// A bed, with `strip` a host's own layer drawn over the area by the canvas's start edge in each pass, as an app's tool
/// strip that follows the page shows.
fn bed_of(layout: Layout<usize>, config: DockConfig, motion: MotionMode, layered: bool, specs: Specs, strip: bool) -> Bed {
    let workspace = Rc::new(RefCell::new(Arc::new(Workspace::new(layout))));
    let bodies: Bodies = Rc::default();
    let sources: Sources = Rc::default();
    let previewed: Previewed = Rc::default();
    let (held, seen, reported, specs) = (Rc::clone(&workspace), Rc::clone(&bodies), Rc::clone(&sources), Tracked::new(specs));
    let shows = Rc::clone(&previewed);
    let mut fixture = Fixture::new(move |ui| {
        seen.borrow_mut().clear();
        let mut workspace = held.borrow().clone();
        let mut panels = Panels { bodies: Rc::clone(&seen) };
        let area = DockArea::new("Dock", Bind::bound(&mut workspace), &specs, &mut panels, config.clone());
        let output = if layered {
            let room = ui.max_rect();
            egui::Area::new(egui::Id::unique("dock layer"))
                .order(egui::Order::Middle)
                .fixed_pos(room.min)
                .show(ui.ctx(), |ui| {
                    ui.set_min_size(room.size());
                    ui.set_max_size(room.size());
                    area.show(ui)
                })
                .inner
        } else {
            area.show(ui)
        };
        if strip {
            // As an app keeps its tool strip by the page: the floating window of [`STRIP_PANEL`] moves, in the app's own
            // workspace, to the canvas's start edge as the area showed it.
            let canvas = seen.borrow().iter().find(|(panel, _, _)| *panel == CANVAS).map(|(_, rect, _)| *rect);
            if let Some(canvas) = canvas {
                let rect = Rect::from_min_size(canvas.min + STRIP_AT, STRIP);
                let lone = Specs { lone: false };
                drop(Arc::make_mut(&mut workspace).apply(Action::move_floating(STRIP_PANEL, rect), false, |panel: &usize| lone.permissions(panel)));
            }
        }
        *reported.borrow_mut() = output.sources.iter().map(|source| (source.kind.clone(), source.rect)).collect();
        *shows.borrow_mut() = output.previewed;
        *held.borrow_mut() = workspace;
    });
    fixture.room(ROOM).motion(motion).settle();
    Bed { fixture, workspace, bodies, sources, previewed }
}

pub(crate) fn live() -> DockConfig {
    DockConfig::default().live_drag(true)
}

impl Bed {
    pub(crate) fn layout(&self) -> Layout<usize> {
        self.workspace.borrow().layout().clone()
    }

    /// Where the body of `panel` showed in the last pass, with its layer; `None` where it did not show.
    pub(crate) fn body(&self, panel: usize) -> Option<(Rect, LayerId)> {
        self.bodies.borrow().iter().rev().find(|(shown, _, _)| *shown == panel).map(|(_, rect, layer)| (*rect, *layer))
    }

    /// The places the body of `panel` showed at in the last pass, each once.
    pub(crate) fn places(&self, panel: usize) -> Vec<(Rect, LayerId)> {
        let mut places: Vec<(Rect, LayerId)> = Vec::new();
        for (shown, rect, layer) in self.bodies.borrow().iter() {
            if *shown == panel && !places.contains(&(*rect, *layer)) {
                places.push((*rect, *layer));
            }
        }
        places
    }

    /// The rect of the first source the area reported that `kind` picks.
    pub(crate) fn source(&self, kind: impl Fn(&SourceKind<usize>) -> bool) -> Rect {
        self.sources.borrow().iter().find(|(source, _)| kind(source)).map(|(_, rect)| *rect).expect("the area reports the source")
    }

    /// The layout a release in the last pass would have made; `None` without a live drag.
    pub(crate) fn previewed(&self) -> Option<Layout<usize>> {
        self.previewed.borrow().clone()
    }

    /// Every body the last pass drew: its panel, rect and layer's order.
    pub(crate) fn drawn(&self) -> Vec<(usize, Rect, egui::Order)> {
        self.bodies.borrow().iter().map(|(panel, rect, layer)| (*panel, *rect, layer.order)).collect()
    }

    /// The rects of the sources the area reported that `kind` picks.
    pub(crate) fn sources_where(&self, kind: impl Fn(&SourceKind<usize>) -> bool) -> Vec<Rect> {
        self.sources.borrow().iter().filter(|(source, _)| kind(source)).map(|(_, rect)| *rect).collect()
    }

    pub(crate) fn tab(&self, panel: usize) -> Rect {
        self.source(|kind| *kind == SourceKind::Tab(panel))
    }

    /// Presses at `from` and moves the held pointer to `to` in steps, then runs two frames more there.
    pub(crate) fn drag(&mut self, from: Pos2, to: Pos2) {
        self.fixture.frame(vec![moved(from)]);
        self.fixture.frame(vec![press(from)]);
        self.move_to(from, to);
    }

    /// Moves the held pointer from `from` to `to` in steps, then runs two frames more there.
    pub(crate) fn move_to(&mut self, from: Pos2, to: Pos2) {
        for step in 1..=6 {
            self.fixture.frame(vec![moved(from + (to - from) * (step as f32 / 6.0))]);
        }
        self.fixture.frame(Vec::new());
        self.fixture.frame(Vec::new());
    }

    /// Lets the motion run out.
    pub(crate) fn rest(&mut self) {
        for _ in 0..4 {
            self.fixture.advance(0.25);
            self.fixture.frame(Vec::new());
        }
    }

    pub(crate) fn release(&mut self, at: Pos2) {
        self.fixture.frame(vec![release(at)]);
        self.fixture.settle();
    }

    /// Presses Escape and lets it up: a press of a key still down is a repeat, which cancels nothing.
    pub(crate) fn escape(&mut self) {
        self.fixture.frame(vec![escape_key(true)]);
        self.fixture.frame(vec![escape_key(false)]);
        self.fixture.settle();
    }

    /// The layer the docked tree shows on: where the canvas's body shows.
    pub(crate) fn base(&self) -> LayerId {
        self.body(CANVAS).or_else(|| self.body(1)).expect("the docked tree shows").1
    }
}

/// Escape going down (`true`) or up.
pub(crate) fn escape_key(pressed: bool) -> Event {
    Event::Key { key: Key::Escape, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
}

fn near(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() <= SLACK && (a.max - b.max).length() <= SLACK
}

/// A point on the canvas, clear of every band, where no spot takes a drop.
fn on_canvas(bed: &Bed) -> Pos2 {
    bed.body(CANVAS).expect("the canvas shows").0.center()
}

/// 1. The dragged unit lifts out with its contents, above the docked tree, and follows the pointer keeping the point
/// grabbed under it. 2. The layout closes up where it was.
#[trial]
fn a_dragged_tab_lifts_follows_the_pointer_and_the_column_closes_up() {
    let mut bed = bed(docked(), live());
    let base = bed.base();
    let (lower, _) = bed.body(6).expect("the lower group shows");
    let grab = bed.tab(5).center();
    let to = on_canvas(&bed);
    bed.drag(grab, to);
    let places = bed.places(5);
    assert_eq!(places.len(), 1, "the lifted panel's body shows in one place: {places:?}");
    let (lifted, layer) = places[0];
    assert_ne!(layer, base, "the lifted panel shows above the docked tree");
    assert!(lifted.contains(to) || lifted.top() > to.y - 60.0, "the lifted panel shows by the pointer: {lifted:?}, {to:?}");
    let (grown, _) = bed.body(6).expect("the lower group shows");
    assert!(grown.height() > lower.height() + 10.0, "the lower group takes the room the lifted panel left: {lower:?} -> {grown:?}");
    assert!(matches!(drag::mark(bed.fixture.ctx()), Some(DropMark::Shown(_))), "no ghost marks the drop");

    let by = Vec2::new(-60.0, 40.0);
    bed.move_to(to, to + by);
    let (followed, _) = bed.body(5).expect("the lifted panel shows");
    assert!(near(followed, lifted.translate(by)), "the lifted panel moves with the pointer: {lifted:?} -> {followed:?}");
    bed.escape();
    assert_eq!(bed.layout(), docked(), "Escape leaves the layout as it was");
}

/// A group dragged by its bar and a floating window dragged by its title row lift and follow the pointer alike.
#[trial]
fn a_group_by_its_bar_and_a_window_by_its_title_row_lift_and_follow_the_pointer() {
    let mut bed = bed(with_window(), live());
    let base = bed.base();
    let bar = bed.source(|kind| *kind == SourceKind::GroupBar(6));
    let (docked_body, _) = bed.body(6).expect("the group shows its panel");
    let to = on_canvas(&bed) + Vec2::new(0.0, 120.0);
    bed.drag(bar.center(), to);
    let (lifted, layer) = bed.body(6).expect("the lifted group shows its panel");
    assert_ne!(layer, base, "the group lifts above the docked tree");
    let (upper, _) = bed.body(5).expect("the other group shows");
    assert!(upper.height() > 200.0, "the column closes up under the group that stays: {upper:?}");
    // The lifted group is far shorter than it was docked: the pointer stays as far below its top as the press was
    // below the docked group's, on its header above the body, rather than at the same share of a height it no longer
    // has.
    let Some(DropMark::Shown(window)) = drag::mark(bed.fixture.ctx()) else { panic!("the lifted group marks where it shows") };
    assert!(window.height() < docked_body.height(), "the lifted group is shorter than it was docked: {docked_body:?} {window:?}");
    let pressed_below = bar.center().y - bar.top();
    assert!((to.y - window.top() - pressed_below).abs() <= SLACK, "the press keeps its place: {pressed_below} below the top, {window:?} {to:?}");
    assert!(to.y < lifted.top(), "the pointer stays on the header, above the body: {lifted:?} {to:?}");
    bed.escape();
    assert_eq!(bed.layout(), with_window(), "Escape leaves the layout as it was");

    let grip = bed.source(|kind| *kind == SourceKind::WindowGrip(8));
    let (before, _) = bed.body(8).expect("the window shows");
    let from = Pos2::new(grip.left() + 30.0, grip.center().y);
    let by = Vec2::new(90.0, 60.0);
    bed.drag(from, from + by);
    let places = bed.places(8);
    assert_eq!(places.len(), 1, "the window's panel shows in one place: {places:?}");
    assert!(near(places[0].0, before.translate(by)), "the window follows the pointer: {before:?} -> {:?}", places[0].0);
    bed.escape();
    assert_eq!(bed.layout(), with_window(), "Escape leaves the window where it was");
}

/// 3. Over a spot the dock shows the layout the drop makes: the panel takes its place and its neighbours make room,
/// before any release. 5. The release makes exactly that layout.
#[trial]
fn over_a_spot_the_dock_shows_the_drop_and_the_release_makes_exactly_it() {
    let mut bed = bed(docked(), live());
    let base = bed.base();
    let (lower, _) = bed.body(6).expect("the lower group shows");
    let grab = bed.tab(5).center();
    // The bottom side of the lower group.
    let to = Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1);
    bed.drag(grab, to);
    bed.rest();
    let (previewed, layer) = bed.body(5).expect("the panel shows where it would land");
    assert_eq!(layer, base, "the panel shows docked in its place");
    let (shrunk, _) = bed.body(6).expect("the lower group shows");
    assert!(previewed.top() >= shrunk.bottom() - SLACK, "the panel shows below the lower group: {shrunk:?}, {previewed:?}");
    assert!(shrunk.height() < lower.height() + SLACK, "the lower group makes room for it: {lower:?} -> {shrunk:?}");
    assert_eq!(bed.layout(), docked(), "nothing changes before the release");
    let neighbours = bed.body(6).expect("the lower group shows").0;
    bed.release(to);
    let layout = bed.layout();
    let column = layout.place(&5).and_then(|place| layout.column(&place)).expect("the panel docks in the column");
    assert_eq!(column.groups.last().map(|group| group.panels.clone()), Some(vec![5]), "the panel docks below the lower group");
    let (landed, _) = bed.body(5).expect("the panel shows");
    assert!(near(landed, previewed), "the release lays the panel out where the preview showed it: {previewed:?} -> {landed:?}");
    assert!(near(bed.body(6).expect("the lower group shows").0, neighbours), "the neighbours stay where the preview put them");
}

/// 3. Leaving the spot takes the preview back: the unit follows the pointer again.
#[trial]
fn leaving_the_spot_takes_the_preview_back_and_the_unit_follows_the_pointer_again() {
    let mut bed = bed(docked(), live());
    let base = bed.base();
    let (lower, _) = bed.body(6).expect("the lower group shows");
    let grab = bed.tab(5).center();
    let spot = Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1);
    bed.drag(grab, spot);
    bed.rest();
    assert_eq!(bed.body(5).expect("the panel shows").1, base, "over the spot the panel shows docked");
    let away = on_canvas(&bed);
    bed.move_to(spot, away);
    let (lifted, layer) = bed.body(5).expect("the panel shows");
    assert_ne!(layer, base, "off the spot the panel is lifted again");
    assert!(lifted.left() < lower.left(), "the lifted panel is by the pointer again: {lifted:?}");
    bed.escape();
    assert_eq!(bed.layout(), docked(), "Escape changes nothing");
}

/// 3. The unit eases into its place over a spot rather than jumping there; with reduced motion it is there at once.
#[trial]
fn the_unit_eases_into_its_place_and_is_there_at_once_with_reduced_motion() {
    let ease = |motion: MotionMode| {
        let mut bed = bed_in(docked(), live(), motion);
        let base = bed.base();
        let (lower, _) = bed.body(6).expect("the lower group shows");
        let spot = Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1);
        let grab = bed.tab(5).center();
        bed.drag(grab, spot);
        let first = bed.body(5).expect("the panel shows");
        bed.rest();
        let rested = bed.body(5).expect("the panel shows");
        bed.escape();
        (first.1 == base, rested.1 == base, first.0, rested.0)
    };
    let (docked_at_once, docked_at_rest, first, rested) = ease(MotionMode::Full);
    assert!(docked_at_rest, "the panel ends docked in its place");
    assert!(!docked_at_once || near(first, rested), "a step before the motion ends, the panel is still on its way: {first:?} -> {rested:?}");
    let (docked_at_once, _, _, _) = ease(MotionMode::Reduced);
    assert!(docked_at_once, "with reduced motion the panel is in its place at once");
}

/// 4. An empty dock side catches the unit well before the window's edge, and shows the dock it opens.
#[trial]
fn an_empty_dock_side_catches_the_unit_well_before_the_edge() {
    let mut bed = bed(start_dock(), live());
    let base = bed.base();
    let (canvas, _) = bed.body(CANVAS).expect("the canvas shows");
    let grab = bed.tab(5).center();
    // A third of a dock column in from the end edge, far beyond the standard band.
    let at = Pos2::new(canvas.right() - 80.0, canvas.center().y);
    bed.drag(grab, at);
    bed.rest();
    let (shown, layer) = bed.body(5).expect("the panel shows");
    assert_eq!(layer, base, "the panel shows docked");
    assert!(shown.left() > canvas.left() && shown.right() >= canvas.right() - SLACK, "the panel shows in a new dock on the end side: {shown:?}");
    let (narrower, _) = bed.body(CANVAS).expect("the canvas shows");
    assert!(narrower.right() < shown.left() + SLACK, "the canvas makes room for the new dock: {narrower:?}");
    bed.release(at);
    assert!(bed.layout().dock_path(DockEdge::End).is_some(), "the release opens the dock it showed");
}

/// 5. A release where no spot takes the unit floats it where it showed.
#[trial]
fn a_release_off_every_spot_floats_the_unit_where_it_showed() {
    let mut bed = bed(docked(), live());
    let grab = bed.tab(5).center();
    let to = on_canvas(&bed);
    bed.drag(grab, to);
    let (lifted, _) = bed.body(5).expect("the panel shows lifted");
    bed.release(to);
    let layout = bed.layout();
    assert!(layout.floating.iter().any(|window| window.contains(&5)), "the panel floats");
    let (floated, _) = bed.body(5).expect("the floated panel shows");
    assert!(near(floated, lifted), "the panel floats where it showed lifted: {lifted:?} -> {floated:?}");
}

/// 6. Escape, the window losing focus, or a release over the place the unit came from, change nothing: the workspace is
/// not even written.
#[trial]
fn escape_focus_loss_and_a_release_at_home_change_nothing() {
    let leaves = |end: &dyn Fn(&mut Bed, Pos2)| {
        let mut bed = bed(docked(), live());
        let before = Arc::clone(&bed.workspace.borrow());
        let (lower, _) = bed.body(6).expect("the lower group shows");
        let grab = bed.tab(5).center();
        let spot = Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1);
        bed.drag(grab, spot);
        bed.rest();
        let base = bed.base();
        let previewing = bed.body(5).is_some_and(|(rect, layer)| layer == base && rect.top() > bed.body(6).map_or(0.0, |(six, _)| six.top()));
        end(&mut bed, spot);
        (previewing, Arc::ptr_eq(&before, &bed.workspace.borrow()), bed.layout() == docked())
    };
    let escape = leaves(&|bed, _| bed.escape());
    assert_eq!(escape, (true, true, true), "Escape after a preview leaves the workspace as it was");
    let blur = leaves(&|bed, _| {
        bed.fixture.frame(vec![Event::WindowFocused(false)]);
        bed.fixture.settle();
    });
    assert_eq!(blur, (true, true, true), "losing focus leaves the workspace as it was");
    let home = leaves(&|bed, spot| {
        // The top of the column, where the panel's group was.
        let home = Pos2::new(spot.x, bed.body(6).map_or(spot.y, |(six, _)| six.top() + 20.0));
        bed.move_to(spot, home);
        bed.release(home);
    });
    assert!(home.2, "a release over the place the panel came from leaves it there");
}

/// Escape while the button is still held, then the release: the drag ends at the Escape and the release makes nothing,
/// neither the float a release over the canvas would make nor the drop a spot shows, for a tab and for a group by its
/// bar.
#[trial]
fn escape_while_held_then_the_release_changes_nothing() {
    for (by_bar, over_spot) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut bed = bed(docked(), live());
        let before = Arc::clone(&bed.workspace.borrow());
        let (lower, _) = bed.body(6).expect("the lower group shows");
        let grab = if by_bar { bed.source(|kind| *kind == SourceKind::GroupBar(5)).center() } else { bed.tab(5).center() };
        let to = if over_spot { Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1) } else { on_canvas(&bed) };
        bed.drag(grab, to);
        bed.rest();
        let lifted = bed.body(5).is_some_and(|(_, layer)| layer != bed.base());
        assert_eq!(lifted, !over_spot, "held (bar: {by_bar}, over a spot: {over_spot}): the panel shows lifted only off a spot");
        bed.fixture.frame(vec![escape_key(true)]);
        bed.fixture.frame(vec![escape_key(false)]);
        let running = drag::active::<craft_ui::docking::GroupDrag<usize>>(bed.fixture.ctx()).is_some()
            || drag::active::<craft_ui::docking::PanelDrag>(bed.fixture.ctx()).is_some();
        assert!(!running, "Escape ends the drag while the button is held (bar: {by_bar}, over a spot: {over_spot})");
        bed.release(to);
        assert!(Arc::ptr_eq(&before, &bed.workspace.borrow()), "the release after Escape writes nothing (bar: {by_bar}, over a spot: {over_spot})");
        assert_eq!(bed.layout(), docked(), "the layout is as it was (bar: {by_bar}, over a spot: {over_spot})");
        let base = bed.base();
        assert!(bed.places(5).iter().all(|(_, layer)| *layer == base), "the panel shows back in the dock");
    }
}

/// Over the middle and each side of another group the live drag offers the drop a drag without it makes, never fewer:
/// joining as a tab, splitting above, below or beside. A panel that may share no column joins no group of another
/// column and stacks in none, live or not: over such a group's middle both float it.
#[trial]
fn over_another_group_the_live_drag_offers_the_drops_the_ghost_does() {
    // Shares of the other group's body: its middle, near its top, its bottom, its start and its end.
    let points = [(0.5, 0.5), (0.5, 0.08), (0.5, 0.92), (0.06, 0.5), (0.94, 0.5)];
    let made = |config: DockConfig, lone: bool, (x, y): (f32, f32)| {
        // `[5]` in a column of its own beside the column of `[6, 7]`, as a host's tool list beside its comments.
        let columns = vec![Column::new(vec![Group::new(vec![5], 0)]), Column::new(vec![Group::new(vec![6, 7], 0)])];
        let root = Node::split(Axis::X, SplitSize::Ratio(0.5), Node::tabs(vec![CANVAS], 0), Node::dock(DockEdge::End, columns));
        let mut bed = bed_of(Layout::new(Some(root), Vec::new()), config, MotionMode::Reduced, false, Specs { lone }, false);
        let grab = bed.tab(5).center();
        let first = on_canvas(&bed);
        bed.drag(grab, first);
        // The other group as it shows now: the live drag has closed the column up around it.
        let (other, _) = bed.body(6).expect("the other group shows");
        let at = other.min + other.size() * Vec2::new(x, y);
        bed.move_to(first, at);
        bed.release(at);
        let layout = bed.layout();
        let mut floats: Vec<Vec<usize>> = layout.floating.iter().map(|window| window.panels().copied().collect()).collect();
        floats.sort();
        (layout.root.clone(), floats)
    };
    for lone in [false, true] {
        for point in points {
            let ghost = made(DockConfig::default(), lone, point);
            let shown = made(live(), lone, point);
            let floats = |made: &(Option<Node<usize>>, Vec<Vec<usize>>)| made.1.iter().any(|panels| panels.contains(&5));
            // Where the ghost docks the panel, the live drag docks it the same way. Where the ghost floats it, the live
            // drag may dock it home (a spot by the place it came from), never fewer.
            if !floats(&ghost) {
                assert_eq!(shown, ghost, "at {point:?} of the other group (sharing no column: {lone}), live and ghost drops agree");
            }
            if !lone {
                assert!(!floats(&shown), "at {point:?} the panel docks");
            }
            if lone && point == (0.5, 0.5) {
                assert!(floats(&ghost) && floats(&shown), "a panel that shares no column floats over another group's middle, live or not");
            }
        }
    }
}

/// A host's window that follows the layout the area shows (a tool strip the app keeps by the page's edge) and lies over
/// a spot in the layout without the unit decides once whether that spot shows its drop: held still there, the area
/// shows one layout, not the lifted unit and the drop by turns as the window moves over the spot and away. Found in a
/// real window: held just past the drag threshold by the window's empty start side, the layout flickered.
#[trial]
fn a_host_layer_that_follows_the_preview_does_not_make_it_flicker() {
    // `[5]` alone in a start dock: lifted, it leaves the start side empty and the canvas, with the strip, moves there.
    let root = Node::split(
        Axis::X,
        SplitSize::Ratio(0.3),
        Node::dock(DockEdge::Start, vec![Column::new(vec![Group::new(vec![5], 0)])]),
        Node::tabs(vec![CANVAS], 0),
    );
    let strip = Floating::single(41, vec![STRIP_PANEL], 0, Rect::from_min_size(Pos2::new(320.0, 46.0), STRIP));
    let mut bed = bed_of(Layout::new(Some(root), vec![strip]), live(), MotionMode::Reduced, false, Specs { lone: false }, true);
    // Just past the drag threshold from the tab, where the strip lies once the unit is lifted and the canvas has
    // moved to the window's start edge, and inside the band that opens a dock on the empty start side.
    let grab = bed.tab(5).center();
    let at = grab + Vec2::new(26.0, 8.0);
    bed.fixture.frame(vec![moved(grab)]);
    bed.fixture.frame(vec![press(grab)]);
    for step in 1..=3 {
        bed.fixture.frame(vec![moved(grab + (at - grab) * (step as f32 / 3.0))]);
    }
    for _ in 0..4 {
        bed.fixture.frame(Vec::new());
    }
    let mut seen = Vec::new();
    for _ in 0..8 {
        bed.fixture.frame(Vec::new());
        seen.push(bed.body(CANVAS).map(|(rect, _)| rect.left()));
    }
    assert!(seen.windows(2).all(|pair| pair[0] == pair[1]), "held still, the area shows one layout: canvas left edges {seen:?}");
    bed.escape();
}

/// Drags tab 5 over the canvas, then to `spot` as the lifted layout places it, then moves out of the spot along `step` until the preview leaves it and back until it shows
/// again (the spot's edge, with any hold), then shakes the pointer between there and `out` steps further out. Returns
/// whether each shaken frame still showed the spot's drop.
fn shaken(bed: &mut Bed, spot: impl Fn(&Bed) -> Pos2, step: Vec2, out: f32) -> Vec<bool> {
    let grab = bed.tab(5).center();
    let canvas = on_canvas(bed);
    bed.drag(grab, canvas);
    bed.rest();
    let spot = spot(bed);
    bed.move_to(canvas, spot);
    bed.rest();
    let shown = bed.previewed().expect("over the spot the area shows the drop");
    let mut at = spot;
    for _ in 0..200 {
        if bed.previewed().as_ref() != Some(&shown) {
            break;
        }
        at += step;
        bed.fixture.frame(vec![moved(at)]);
    }
    assert!(bed.previewed().as_ref() != Some(&shown), "the preview leaves the spot once the pointer is out of it");
    for _ in 0..200 {
        if bed.previewed().as_ref() == Some(&shown) {
            break;
        }
        at -= step;
        bed.fixture.frame(vec![moved(at)]);
    }
    assert_eq!(bed.previewed().as_ref(), Some(&shown), "the spot shows its drop again");
    let edge = at;
    let kept = (0..10)
        .map(|wobble| {
            bed.fixture.frame(vec![moved(if wobble % 2 == 0 { edge + step * out } else { edge })]);
            bed.previewed().as_ref() == Some(&shown)
        })
        .collect();
    bed.escape();
    kept
}

/// A pointer that shakes on the edge of the spot whose drop shows keeps that layout: the preview leaves the spot only
/// once the pointer is clearly past it, not at every frame the pointer crosses its edge.
#[trial]
fn a_shaking_pointer_on_a_spots_edge_keeps_one_layout() {
    let mut bed = bed(docked(), live());
    // The bottom side of the lower group, then up and out of it toward its middle.
    let bottom = |bed: &Bed| {
        let (lower, _) = bed.body(6).expect("the lower group shows");
        Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1)
    };
    let kept = shaken(&mut bed, bottom, Vec2::new(0.0, -2.0), 2.0);
    assert!(kept.iter().all(|kept| *kept), "four points past the edge and back, the drop stays shown: {kept:?}");
}

/// The same where the pointer shakes into a group the panel may not join (it shares no column): the group's middle
/// shows nothing for it, so it does not take the pointer from the spot shown either.
#[trial]
fn a_shaking_pointer_toward_a_spot_the_unit_may_not_take_keeps_one_layout() {
    // `[5]` in a column of its own beside the column of `[6, 7]`, as a host's tool list beside its comments.
    let columns = vec![Column::new(vec![Group::new(vec![5], 0)]), Column::new(vec![Group::new(vec![6, 7], 0)])];
    let root = Node::split(Axis::X, SplitSize::Ratio(0.5), Node::tabs(vec![CANVAS], 0), Node::dock(DockEdge::End, columns));
    let mut bed = bed_of(Layout::new(Some(root), Vec::new()), live(), MotionMode::Reduced, false, Specs { lone: true }, false);
    // The start edge of the other column, where the panel docks beside it, then into that column.
    let edge = |bed: &Bed| {
        let (other, _) = bed.body(6).expect("the other group shows");
        Pos2::new(other.left() + 2.0, other.center().y)
    };
    let kept = shaken(&mut bed, edge, Vec2::new(2.0, 0.0), 5.0);
    assert!(kept.iter().all(|kept| *kept), "ten points into the group and back, the drop stays shown: {kept:?}");
}

/// As an app lays out a tool list that shares no column on the start side and comments on the end side: shakes the
/// pointer 22 points across the start edge of the comments' dock, between the spots there, at offsets from that edge;
/// returns the offsets where the shown layout swapped.
fn swaps_between_two_spots() -> Vec<i32> {
    let root = Node::split(
        Axis::X,
        SplitSize::Ratio(0.25),
        Node::dock(DockEdge::Start, vec![Column::new(vec![Group::new(vec![5], 0)])]),
        Node::split(
            Axis::X,
            SplitSize::Ratio(0.65),
            Node::tabs(vec![CANVAS], 0),
            Node::dock(DockEdge::End, vec![Column::new(vec![Group::new(vec![6], 0)])]),
        ),
    );
    let mut bed = bed_of(Layout::new(Some(root), Vec::new()), live(), MotionMode::Reduced, false, Specs { lone: true }, false);
    let grab = bed.tab(5).center();
    let canvas = on_canvas(&bed);
    bed.drag(grab, canvas);
    bed.rest();
    let (comments, _) = bed.body(6).expect("the comments show");
    let mut swaps = Vec::new();
    let mut from = canvas;
    for dx in (-40..=40).step_by(4) {
        let a = Pos2::new(comments.left() + dx as f32, comments.center().y);
        let b = a + Vec2::new(22.0, 0.0);
        bed.move_to(from, a);
        let shown: Vec<Option<Layout<usize>>> = (0..8)
            .map(|i| {
                bed.fixture.frame(vec![moved(if i % 2 == 0 { b } else { a })]);
                bed.previewed()
            })
            .collect();
        // Past the first two frames, which may leave one spot for the other once, the layout holds.
        if shown[2..].windows(2).any(|pair| pair[0] != pair[1]) {
            swaps.push(dx);
        }
        from = a;
    }
    bed.escape();
    swaps
}

/// A pointer that shakes across the boundary of two spots keeps one layout.
#[trial]
fn a_pointer_shaking_between_two_spots_keeps_one_layout() {
    let swaps = swaps_between_two_spots();
    assert!(swaps.is_empty(), "shaking 22 points across the comments' start edge, the layout swapped at offsets {swaps:?}");
}

/// As the pointer leaves the window during a drag, a pass may see the session without a pointer: the area keeps
/// showing the unit lifted where it was, not the layout without the drag.
#[trial]
fn the_pointer_leaving_the_window_keeps_the_unit_lifted() {
    let mut bed = bed(docked(), live());
    let base = bed.base();
    let grab = bed.tab(5).center();
    let to = on_canvas(&bed);
    bed.drag(grab, to);
    bed.rest();
    let (lifted, layer) = bed.body(5).expect("the panel shows lifted");
    assert_ne!(layer, base, "the panel lifts");
    bed.fixture.frame(vec![Event::PointerGone]);
    let (now, layer) = bed.body(5).expect("the panel shows");
    assert_ne!(layer, base, "with the pointer gone the panel stays lifted, not back in its dock");
    assert!(near(now, lifted), "it stays where it was: {lifted:?} -> {now:?}");
    bed.escape();
    assert_eq!(bed.layout(), docked(), "Escape leaves the layout as it was");
}

/// A unit picked up over a spot shows that spot's drop from the first frame it lifts: no frame shows it lifted with the
/// layout closed up before the drag has the spots to know the pointer is over one.
#[trial]
fn a_unit_picked_up_over_a_spot_shows_its_drop_from_the_first_frame() {
    let mut bed = bed(docked(), live());
    let grab = bed.tab(5).center();
    bed.fixture.frame(vec![moved(grab)]);
    bed.fixture.frame(vec![press(grab)]);
    let mut floating = Vec::new();
    for step in 1..=8 {
        let at = grab + Vec2::new(4.0 * step.min(4) as f32, 0.0);
        bed.fixture.frame(vec![moved(at)]);
        // A release that floats the unit is what a lifted unit with no spot under it shows.
        floating.push(bed.previewed().is_some_and(|layout| layout.floating.iter().any(|window| window.contains(&5))));
    }
    assert!(bed.body(5).is_some_and(|(_, layer)| layer != bed.base()), "the panel lifts");
    assert!(!floating.iter().any(|floats| *floats), "held over a spot, no frame shows the unit lifted with no spot: {floating:?}");
    bed.escape();
}

/// A tab dragged along its own strip shows its new order live and keeps it on release; dropped back where it was, it
/// changes nothing.
#[trial]
fn a_tab_reordered_in_its_own_strip_shows_the_order_and_keeps_it() {
    let mut bed = bed(docked(), live());
    let six = bed.tab(6);
    let seven = bed.tab(7);
    let past = Pos2::new(seven.right() + 4.0, seven.center().y);
    bed.drag(six.center(), past);
    bed.rest();
    bed.release(past);
    let layout = bed.layout();
    let group = layout.place(&6).and_then(|place| layout.group(&place)).expect("the tab stays in its group").panels.clone();
    assert_eq!(group, vec![7, 6], "the tab moved past its neighbour");
}

/// 7. Where a release would put the unit is said politely when that changes.
#[trial]
fn where_a_release_would_put_the_unit_is_said_when_it_changes() {
    let mut bed = bed(docked(), live());
    let (lower, _) = bed.body(6).expect("the lower group shows");
    let grab = bed.tab(5).center();
    let _ = take_output(bed.fixture.ctx());
    let canvas = on_canvas(&bed);
    bed.drag(grab, canvas);
    let said = take_output(bed.fixture.ctx()).announcements;
    assert!(said.iter().any(|said| said.contains("Panel 5") && said.contains("float")), "the float is said: {said:?}");
    let spot = Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1);
    bed.move_to(canvas, spot);
    let said = take_output(bed.fixture.ctx()).announcements;
    assert!(said.iter().any(|said| said.contains("Panel 5") && said.contains("Panel 6")), "the dock beside the lower group is said: {said:?}");
    bed.fixture.frame(vec![moved(spot)]);
    let said = take_output(bed.fixture.ctx()).announcements;
    assert!(said.is_empty(), "nothing more is said while the place stays: {said:?}");
    bed.escape();
}

/// 8. Off by default: the panel stays where it is during the drag and a ghost marks the region.
#[trial]
fn without_live_drag_the_panel_stays_and_a_ghost_marks_the_drop() {
    let mut bed = bed(docked(), DockConfig::default());
    let base = bed.base();
    let (upper, _) = bed.body(5).expect("the upper group shows");
    let (lower, _) = bed.body(6).expect("the lower group shows");
    let grab = bed.tab(5).center();
    let spot = Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1);
    bed.drag(grab, spot);
    assert_eq!(bed.body(5), Some((upper, base)), "the panel stays in its group while dragged");
    assert!(matches!(drag::mark(bed.fixture.ctx()), Some(DropMark::Region { .. })), "a ghost marks the region");
    bed.escape();
}

/// 5. A release outside the window, where no target takes the drop, floats the unit where it showed too.
#[trial]
fn a_release_outside_the_window_floats_the_unit_where_it_showed() {
    let mut bed = bed(docked(), live());
    let grab = bed.tab(5).center();
    let to = Pos2::new(ROOM.x * 0.5, 30.0);
    bed.drag(grab, to);
    let out = Pos2::new(ROOM.x * 0.5, -1.0);
    bed.move_to(to, out);
    let (lifted, _) = bed.body(5).expect("the panel shows lifted");
    bed.release(out);
    let layout = bed.layout();
    assert!(layout.floating.iter().any(|window| window.contains(&5)), "the panel floats: {layout:?}");
    let (floated, _) = bed.body(5).expect("the floated panel shows");
    assert!(near(floated, lifted), "the panel floats where it showed lifted: {lifted:?} -> {floated:?}");
}

/// From a spot that leaves the unit in place back to no spot, the unit is lifted out again: it shows in one place, under
/// the pointer, and not also in the layout it came from. (Found by the chaos run: the layout shown at home was kept for
/// the lifted unit.)
#[trial]
fn from_home_back_to_no_spot_the_unit_is_lifted_out_again() {
    let mut bed = bed(docked(), live());
    let base = bed.base();
    let grab = bed.tab(5).center();
    let canvas = on_canvas(&bed);
    bed.drag(grab, canvas);
    // Back over the place the panel came from: the top of the column, where its group was.
    let home = grab + Vec2::new(0.0, 40.0);
    bed.move_to(canvas, home);
    bed.rest();
    assert_eq!(bed.body(5).map(|(_, layer)| layer), Some(base), "over its own place the panel shows where it was");
    bed.move_to(home, canvas);
    let places = bed.places(5);
    assert_eq!(places.len(), 1, "lifted again, the panel shows in one place: {places:?}");
    assert_ne!(places[0].1, base, "lifted again, the panel shows above the docked tree");
    bed.escape();
}

/// A dock area an app shows on a layer of its own, above the window's base, shows the drop live as one on the base does.
/// (Found in a real window: the area's own layer was taken for something lying over it.)
#[trial]
fn an_area_on_a_layer_of_its_own_shows_the_drop_live() {
    let mut bed = bed_with(docked(), live(), MotionMode::Reduced, true);
    let own = bed.base();
    let (lower, _) = bed.body(6).expect("the lower group shows");
    let grab = bed.tab(5).center();
    let to = Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1);
    bed.drag(grab, to);
    let (shown, layer) = bed.body(5).expect("the panel shows");
    assert_eq!(layer, own, "the panel shows docked in the area's layer, where the drop puts it");
    assert!(shown.top() >= bed.body(6).expect("the lower group shows").0.bottom() - SLACK, "the panel shows below the lower group: {shown:?}");
    bed.release(to);
    let layout = bed.layout();
    let column = layout.place(&5).and_then(|place| layout.column(&place)).expect("the panel docks in the column");
    assert_eq!(column.groups.last().map(|group| group.panels.clone()), Some(vec![5]), "the release makes the drop shown");
}

/// A floating window dragged by its title row ends its drag when the window loses focus, as it does without live
/// dragging: nothing moves, and the next press starts a drag of its own. (Found by the chaos run: the drag of a window
/// whose title row no longer showed outlived the focus loss.)
#[trial]
fn a_title_row_drag_ends_when_the_window_loses_focus() {
    for config in [DockConfig::default(), live()] {
        let mut bed = bed(with_window(), config);
        let grip = bed.source(|kind| *kind == SourceKind::WindowGrip(8));
        let from = Pos2::new(grip.left() + 30.0, grip.center().y);
        bed.drag(from, from + Vec2::new(120.0, 90.0));
        assert!(drag::active::<craft_ui::docking::GroupDrag<usize>>(bed.fixture.ctx()).is_some(), "the window's drag runs");
        bed.fixture.frame(vec![Event::WindowFocused(false)]);
        bed.fixture.settle();
        bed.fixture.frame(vec![Event::WindowFocused(true), release(from + Vec2::new(120.0, 90.0))]);
        bed.fixture.settle();
        assert!(drag::active::<craft_ui::docking::GroupDrag<usize>>(bed.fixture.ctx()).is_none(), "the drag ended with the focus");
        assert_eq!(bed.layout(), with_window(), "nothing moved");
    }
}

/// Escape ends a floating window's title-row drag, live or not: nothing moves, and no drag runs on.
#[trial]
fn escape_ends_a_title_row_drag() {
    for config in [DockConfig::default(), live()] {
        let mut bed = bed(with_window(), config);
        let grip = bed.source(|kind| *kind == SourceKind::WindowGrip(8));
        let from = Pos2::new(grip.left() + 30.0, grip.center().y);
        bed.drag(from, from + Vec2::new(120.0, 90.0));
        bed.escape();
        assert!(drag::active::<craft_ui::docking::GroupDrag<usize>>(bed.fixture.ctx()).is_none(), "Escape ends the drag");
        bed.release(from + Vec2::new(120.0, 90.0));
        assert_eq!(bed.layout(), with_window(), "nothing moved");
    }
}

/// A drag held still, lifted or over a spot, with the motion run out, runs one pass a frame and asks for no other: the
/// preview stays as it is without discarding passes or repainting.
#[trial]
fn a_held_preview_runs_one_pass_a_frame_and_asks_for_no_repaint() {
    for motion in [MotionMode::Full, MotionMode::Reduced] {
        for over_spot in [false, true] {
            let mut bed = bed_in(docked(), live(), motion);
            let (lower, _) = bed.body(6).expect("the lower group shows");
            let grab = bed.tab(5).center();
            let to = if over_spot { Pos2::new(lower.center().x, lower.bottom() - lower.height() * 0.1) } else { on_canvas(&bed) };
            bed.drag(grab, to);
            bed.rest();
            for _ in 0..4 {
                bed.fixture.frame(Vec::new());
                let (passes, repaint) = (bed.fixture.passes(), bed.fixture.repaint_requested());
                assert_eq!(
                    (passes, repaint),
                    (1, false),
                    "held still ({motion:?}, over a spot: {over_spot}), a frame runs one pass and asks for no other"
                );
            }
            bed.escape();
        }
    }
}
