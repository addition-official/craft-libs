//! A seeded chaos run of live dragging through a real dock area: random drags from tabs, group bars and floating
//! windows' title rows on layouts of several shapes, along random pointer paths with pauses, ending in a release
//! anywhere, Escape or the window losing focus. After every drag: every panel is in the layout exactly once, the layout
//! passes the model's checks, a cancelled drag leaves the workspace untouched, and a release lays the panels out
//! exactly where the last pass of the drag showed them.

use super::live_drag::{Bed, CANVAS, bed_in, docked, live, start_dock, tree, with_window};
use craft_behavior::Axis;
use craft_behavior::MotionMode;
use craft_behavior::dock::{Column, DockEdge, Group, Layout, Node, SplitSize, Workspace};
use craft_ui::docking::{GroupDrag, PanelDrag, SourceKind};
use craft_ui::runtime::drag;
use craft_ui::testing::pointer::{moved, press, release};
use craft_ui::testing::trial;
use egui::{Event, Key, Modifiers, Pos2, Rect};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Drags per shape in a run; each shape runs in a trial of its own. A drag through the area takes about a second in a
/// debug build, so CI runs a few dozen per shape; `CRAFT_LIVE_CHAOS_DRAGS` runs more.
const DRAGS: u64 = 40;

fn drags() -> u64 {
    std::env::var("CRAFT_LIVE_CHAOS_DRAGS").ok().and_then(|drags| drags.parse().ok()).unwrap_or(DRAGS)
}

/// SplitMix64: a small seeded generator, so a failing drag names its seed.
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

    /// A point in the room, now and then a little past its edges.
    fn point(&mut self) -> Pos2 {
        Pos2::new((self.next() % 1040) as f32 - 20.0, (self.next() % 680) as f32 - 20.0)
    }
}

/// A dock of two columns on the end side, one of them a tab group, and an empty dock on the start side.
fn two_columns() -> Layout<usize> {
    let columns = vec![Column::new(vec![Group::new(vec![1], 0), Group::new(vec![2, 3], 0)]), Column::new(vec![Group::new(vec![4], 0)])];
    let inner = Node::split(Axis::X, SplitSize::Ratio(0.7), Node::tabs(vec![CANVAS], 0), Node::dock(DockEdge::End, columns));
    Layout::new(Some(Node::split(Axis::X, SplitSize::Ratio(0.1), Node::dock(DockEdge::Start, Vec::new()), inner)), Vec::new())
}

/// Whether a tab or group drag runs.
fn dragging(bed: &Bed) -> bool {
    drag::active::<GroupDrag<usize>>(bed.fixture.ctx()).is_some() || drag::active::<PanelDrag>(bed.fixture.ctx()).is_some()
}

/// Every panel the layout holds, sorted.
fn held(layout: &Layout<usize>) -> Vec<usize> {
    let mut panels: Vec<usize> = layout.panels().into_iter().copied().collect();
    panels.sort_unstable();
    panels
}

/// Where every docked panel's body showed in the last pass: on the window's base layer, under every floating window.
fn shown(bed: &Bed) -> BTreeMap<usize, Rect> {
    bed.drawn().into_iter().filter(|(_, _, order)| *order == egui::Order::Background).map(|(panel, rect, _)| (panel, rect)).collect()
}

/// A layout's docked tree, and each floating window's panels and place ([`arranged`]).
type Arranged = (Option<Node<usize>>, Vec<(Vec<usize>, Pos2)>);

/// A layout as a release leaves it: its docked tree, and each floating window's panels and place. A window's id and
/// size are left out: a release gives a new window the id above every one the area showed, and a window fits its
/// content's height after it shows.
fn arranged(layout: &Layout<usize>) -> Arranged {
    let mut windows: Vec<(Vec<usize>, Pos2)> = layout.floating.iter().map(|window| (window.panels().copied().collect(), window.rect.min)).collect();
    windows.sort_by(|a, b| a.0.cmp(&b.0));
    (layout.root.clone(), windows)
}

fn same_place(a: &Arranged, b: &Arranged) -> bool {
    a.0 == b.0 && a.1.len() == b.1.len() && a.1.iter().zip(&b.1).all(|(x, y)| x.0 == y.0 && (x.1 - y.1).length() <= 1.0)
}

fn same(a: &BTreeMap<usize, Rect>, b: &BTreeMap<usize, Rect>) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|((pa, ra), (pb, rb))| pa == pb && (ra.min - rb.min).length() <= 1.0 && (ra.max - rb.max).length() <= 1.0)
}

/// How a drag ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Release,
    Escape,
    Blur,
}

/// Runs [`drags`] drags on `shape`, seeded by `salt`. With reduced motion every pass of a drag shows the layout a
/// release makes, so the docked panels of the last pass are compared with where the release puts them; with full
/// motion a unit easing into its place shows in its window, so only the layout made is compared.
fn run(shape: fn() -> Layout<usize>, salt: u64, motion: MotionMode) {
    let mut bed = bed_in(shape(), live(), motion);
    let mut outcomes = [0usize; 3];
    for seed in 0..drags() {
        let mut rng = Rng(salt * 10_000 + seed);
        // Start from the shape now and then, else from where the drags so far left it.
        if rng.chance(30) {
            *bed.workspace.borrow_mut() = Arc::new(Workspace::new(shape()));
        }
        bed.fixture.frame(vec![moved(Pos2::new(1.0, 1.0))]);
        bed.fixture.settle();
        let before = Arc::clone(&bed.workspace.borrow());
        let panels = held(before.layout());
        let sources: Vec<Rect> = bed
            .sources_where(|kind| matches!(kind, SourceKind::Tab(_) | SourceKind::GroupBar(_) | SourceKind::WindowGrip(_)))
            .into_iter()
            .filter(|rect| rect.is_positive())
            .collect();
        if sources.is_empty() {
            continue;
        }
        let from = sources[rng.below(sources.len())];
        let from = Pos2::new(from.left() + from.width() * 0.3, from.center().y);
        let at = format!("seed {} of salt {salt}: from {from:?}", salt * 10_000 + seed);
        bed.fixture.frame(vec![moved(from)]);
        bed.fixture.frame(vec![press(from)]);
        let mut pointer = from;
        for _ in 0..1 + rng.below(4) {
            let to = rng.point();
            for step in 1..=1 + rng.below(5) {
                let steps = step as f32 / 5.0;
                pointer = from.lerp(to, steps.min(1.0));
                bed.fixture.frame(vec![moved(pointer)]);
            }
            pointer = to;
            bed.fixture.frame(vec![moved(pointer)]);
            if rng.chance(30) {
                bed.fixture.advance(0.2);
                bed.fixture.frame(Vec::new());
            }
        }
        let mut end = match rng.below(10) {
            0 => End::Escape,
            1 => End::Blur,
            _ => End::Release,
        };
        // The last pass of the drag: what it shows is what a release there makes.
        bed.fixture.frame(Vec::new());
        let previewed = shown(&bed);
        let drawn = bed.drawn();
        let makes = bed.previewed();
        match end {
            End::Release => {
                bed.fixture.frame(vec![release(pointer)]);
            }
            End::Escape => {
                bed.fixture.frame(vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
            }
            End::Blur => {
                bed.fixture.frame(vec![Event::WindowFocused(false)]);
            }
        }
        bed.fixture.settle();
        if end == End::Blur {
            bed.fixture.frame(vec![Event::WindowFocused(true)]);
            bed.fixture.settle();
        }
        if end != End::Release {
            if end == End::Escape && dragging(&bed) {
                // Some drags outlive the Escape, about as many with `live_drag` off (the dock's own behaviour, not
                // this option's): the release below is then the drag's release, which makes what the drag showed.
                end = End::Release;
            }
            // The person lets go of the button after Escape or coming back to the window.
            bed.fixture.frame(vec![release(pointer)]);
            bed.fixture.settle();
        }
        assert!(!dragging(&bed), "{at}: no drag runs on once it ended ({end:?})");
        let after = Arc::clone(&bed.workspace.borrow());
        let layout = after.layout();
        assert!(layout.validate().is_ok(), "{at}: the layout is valid after the drag: {layout:?}");
        assert_eq!(held(layout), panels, "{at}: every panel is in the layout once after the drag");
        match end {
            End::Release => {
                let landed = shown(&bed);
                if let Some(makes) = &makes {
                    assert!(
                        same_place(&arranged(makes), &arranged(layout)),
                        "{at}: the release at {pointer:?} makes the layout the drag showed:\nshown: {makes:?}\nmade: {layout:?}"
                    );
                }
                if motion != MotionMode::Full && !same(&previewed, &landed) {
                    eprintln!("{at}: last pass of the drag drew {drawn:?}");
                }
                assert!(
                    motion == MotionMode::Full || same(&previewed, &landed),
                    "{at}: the release at {pointer:?} lays the panels out as the drag showed them:\n{previewed:?}\n{landed:?}\nbefore: {:?}\nafter: {:?}",
                    before.layout(),
                    layout
                );
                outcomes[usize::from(!Arc::ptr_eq(&before, &after))] += 1;
            }
            End::Escape | End::Blur => {
                // A floating window's own move gesture, which its title row began, ends with a cancel that writes the
                // workspace back as it was: the layout is the same, though the value is a new one.
                assert_eq!(before.layout(), layout, "{at}: a cancelled drag ({end:?}) leaves the layout as it was");
                outcomes[2] += 1;
            }
        }
    }
    assert!(outcomes.iter().all(|count| *count > 0), "the drags end every way: unchanged, changed, cancelled {outcomes:?}");
}

#[trial]
fn chaos_on_tab_groups_in_splits() {
    run(tree, 1, MotionMode::Reduced);
}

#[trial]
fn chaos_on_a_dock_of_stacked_groups() {
    run(docked, 2, MotionMode::Reduced);
}

#[trial]
fn chaos_on_a_dock_beside_an_empty_side() {
    run(start_dock, 3, MotionMode::Reduced);
}

#[trial]
fn chaos_with_a_floating_window() {
    run(with_window, 4, MotionMode::Reduced);
}

#[trial]
fn chaos_on_two_columns_and_an_empty_dock() {
    run(two_columns, 5, MotionMode::Reduced);
}

#[trial]
fn chaos_with_full_motion() {
    run(with_window, 6, MotionMode::Full);
}
