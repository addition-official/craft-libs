//! A seeded chaos run of the model side of live dragging (`docking::live`): thousands of random lifts, spots and
//! releases on layouts of several shapes, walking each layout through the drops it makes. After every step: every panel
//! is in the layout exactly once, the layout passes the model's own checks, a drop shown is the action's result on the
//! real layout, and a spot that leaves the unit home changes nothing.

use craft_behavior::dock::{Column, DockEdge, Floating, Group, Layout, Node, PanelPlace, Permissions, SplitSize};
use craft_behavior::{Axis, DockSide};
use craft_ui::docking::DockSpot;
use craft_ui::docking::DragUnit;
use craft_ui::docking::live::{self, LiveSpot};
use craft_ui::testing::trial;
use egui::{Pos2, Rect, Vec2};

/// How many random runs; each makes several drags on one layout.
const RUNS: u64 = 10_000;
/// The canvas of the shapes that have one: it may not move.
const CANVAS: u32 = 99;

/// SplitMix64: a small seeded generator, so a failing run names its seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> Option<T> {
        (!items.is_empty()).then(|| items[self.below(items.len())].clone())
    }

    fn point(&mut self) -> Pos2 {
        Pos2::new((self.next() % 1300) as f32 - 50.0, (self.next() % 900) as f32 - 50.0)
    }
}

fn window(id: u64, panels: Vec<u32>, at: Pos2) -> Floating<u32> {
    Floating::single(id, panels, 0, Rect::from_min_size(at, Vec2::new(260.0, 220.0)))
}

/// The shapes: tab groups in splits, a dock of stacked groups beside a canvas, two docks with several columns, floating
/// windows, and an empty dock.
fn shape(which: usize) -> Layout<u32> {
    let tabs = |panels: Vec<u32>| Node::tabs(panels, 0);
    let column = |groups: Vec<Vec<u32>>| Column::new(groups.into_iter().map(|panels| Group::new(panels, 0)).collect());
    match which % 6 {
        0 => {
            let row = Node::split(Axis::X, SplitSize::Ratio(0.5), tabs(vec![1, 2]), tabs(vec![3]));
            Layout::new(Some(Node::split(Axis::Y, SplitSize::Ratio(0.3), tabs(vec![4]), row)), Vec::new())
        }
        1 => {
            let dock = Node::dock(DockEdge::End, vec![column(vec![vec![5], vec![6, 7], vec![8]])]);
            Layout::new(Some(Node::split(Axis::X, SplitSize::Ratio(0.7), tabs(vec![CANVAS]), dock)), Vec::new())
        }
        2 => {
            let start = Node::dock(DockEdge::Start, vec![column(vec![vec![1, 2]]), column(vec![vec![3], vec![4]])]);
            let end = Node::dock(DockEdge::End, vec![column(vec![vec![5]]), column(vec![vec![6, 7]])]);
            let inner = Node::split(Axis::X, SplitSize::Ratio(0.8), tabs(vec![CANVAS]), end);
            Layout::new(Some(Node::split(Axis::X, SplitSize::Ratio(0.2), start, inner)), Vec::new())
        }
        3 => {
            let dock = Node::dock(DockEdge::End, vec![column(vec![vec![5], vec![6]])]);
            let root = Node::split(Axis::X, SplitSize::Ratio(0.7), tabs(vec![CANVAS]), dock);
            Layout::new(Some(root), vec![window(40, vec![10, 11], Pos2::new(100.0, 100.0)), window(41, vec![12], Pos2::new(400.0, 300.0))])
        }
        4 => {
            let empty = Node::dock(DockEdge::Start, Vec::new());
            let dock = Node::dock(DockEdge::End, vec![column(vec![vec![1], vec![2, 3]])]);
            let inner = Node::split(Axis::X, SplitSize::Ratio(0.75), tabs(vec![CANVAS]), dock);
            Layout::new(Some(Node::split(Axis::X, SplitSize::Ratio(0.1), empty, inner)), Vec::new())
        }
        _ => Layout::new(None, vec![window(50, vec![1, 2], Pos2::new(50.0, 50.0)), window(51, vec![3], Pos2::new(500.0, 200.0))]),
    }
}

/// The permissions of one run: everything, or with some panel kept from moving, floating or taking tabs.
fn rights(set: usize, panel: &u32) -> Permissions {
    if *panel == CANVAS {
        return Permissions::PROTECTED;
    }
    match (set % 4, panel % 4) {
        (1, 0) => Permissions::ALL.floatable(false),
        (2, 1) => Permissions::ALL.accepts_tabs(false),
        (3, 2) => Permissions::ALL.movable(false),
        _ => Permissions::ALL,
    }
}

/// Every panel the layout holds, sorted: a panel twice or missing shows as a difference.
fn held(layout: &Layout<u32>) -> Vec<u32> {
    let mut panels: Vec<u32> = layout.panels().into_iter().copied().collect();
    panels.sort_unstable();
    panels
}

/// A unit a drag of the dock moves: a panel by its tab, its group by the group's bar, the dock column that holds it by
/// the column's bar, or the floating window that holds it by its title row.
fn unit_of(rng: &mut Rng, layout: &Layout<u32>, panel: u32) -> DragUnit<u32> {
    let floating = layout.floating.iter().any(|window| window.contains(&panel));
    let in_column = matches!(layout.place(&panel), Some(PanelPlace::Dock { .. }));
    match rng.below(4) {
        1 => DragUnit::Group(panel),
        2 if floating => DragUnit::Window(panel),
        3 if in_column => DragUnit::Column(panel),
        _ => DragUnit::Panel(panel),
    }
}

fn spot_of(rng: &mut Rng, panels: &[u32]) -> Option<DockSpot<u32>> {
    let sides = [DockSide::Start, DockSide::End, DockSide::Top, DockSide::Bottom, DockSide::Center];
    let side = sides[rng.below(sides.len())];
    let anchor = rng.pick(panels)?;
    Some(match rng.below(6) {
        0 => DockSpot::tab(anchor, rng.below(4)),
        1 => DockSpot::group(anchor, side),
        2 => DockSpot::Edge(side),
        3 => DockSpot::seam(anchor, rng.pick(panels)?),
        4 => DockSpot::column(anchor, side),
        _ => DockSpot::NewDock(if rng.chance(50) { DockSide::Start } else { DockSide::End }),
    })
}

#[trial]
fn live_drags_keep_every_panel_once_and_every_layout_valid() {
    let mut checked = (0usize, 0usize, 0usize, 0usize);
    for seed in 0..RUNS {
        let mut rng = Rng(seed);
        let mut layout = shape(rng.below(6));
        let set = rng.below(4);
        let permissions = move |panel: &u32| rights(set, panel);
        let all = held(&layout);
        for step in 0..1 + rng.below(6) {
            let at = format!("seed {seed}, step {step}");
            let Some(panel) = rng.pick(&held(&layout)) else { break };
            let unit = unit_of(&mut rng, &layout, panel);
            let rect = Rect::from_min_size(rng.point(), Vec2::new(40.0 + rng.below(400) as f32, 40.0 + rng.below(400) as f32));
            let Some((lifted, window)) = live::lift(&layout, &unit, rect, None) else {
                panic!("{at}: a unit in the layout lifts: {unit:?} in {layout:?}");
            };
            assert!(lifted.validate().is_ok(), "{at}: the layout without the unit is valid: {lifted:?}");
            let mut apart: Vec<u32> = held(&lifted).into_iter().chain(window.panels().copied()).collect();
            apart.sort_unstable();
            assert_eq!(apart, all, "{at}: lifted, every panel is in the layout or the lifted window once");
            let mut moving = live::moving(&layout, &unit);
            moving.sort_unstable();
            let mut carried: Vec<u32> = window.panels().copied().collect();
            carried.sort_unstable();
            assert_eq!(carried, moving, "{at}: the lifted window carries the panels the unit moves");
            assert_eq!(window.rect, rect, "{at}: the lifted window shows where it was asked");

            let panels: Vec<u32> = held(&lifted);
            let spot = spot_of(&mut rng, &panels);
            let shown = spot.as_ref().and_then(|spot| live::spot_shown(&layout, spot, &unit, &permissions));
            match shown {
                Some(LiveSpot::Docked { action, after, .. }) => {
                    checked.0 += 1;
                    assert!(after.validate().is_ok(), "{at}: the layout a drop shows is valid: {after:?}");
                    assert_eq!(held(&after), all, "{at}: the drop shown keeps every panel once");
                    assert!(!after.same_arrangement(&layout), "{at}: a drop shown changes the arrangement");
                    let mut made = layout.clone();
                    assert!(made.apply_with_permissions(action.clone(), permissions).is_ok(), "{at}: the model takes the action shown");
                    assert_eq!(made, *after, "{at}: the release makes exactly the layout shown");
                    if rng.chance(60) {
                        layout = *after;
                    }
                }
                Some(LiveSpot::Home) => checked.1 += 1,
                _ => {
                    let floats = rng.chance(80);
                    if let Some(action) = live::lifted_drop(&layout, &unit, (rect, None), floats, &permissions) {
                        checked.2 += 1;
                        let mut made = layout.clone();
                        assert!(made.apply_with_permissions(action, permissions).is_ok(), "{at}: the model takes the float");
                        assert!(made.validate().is_ok(), "{at}: the floated layout is valid");
                        assert_eq!(held(&made), all, "{at}: the float keeps every panel once");
                        let window = made.floating.iter().find(|window| window.contains(unit.lead()));
                        assert!(window.is_some_and(|window| window.rect == rect), "{at}: the unit floats where it showed: {made:?}");
                        if rng.chance(40) {
                            layout = made;
                        }
                    } else {
                        checked.3 += 1;
                    }
                }
            }
        }
    }
    let (docked, home, floated, stayed) = checked;
    assert!(docked > 1000 && home > 100 && floated > 1000 && stayed > 100, "the runs reach every outcome: {checked:?}");
}
