//! A docked panel group.

use craft_ui::buttons::Button;
use craft_ui::contract::{Show as _, ShowContainer as _};
use craft_ui::docking::{DockGroup, DragUnit, GroupGrip, PanelKey, PanelTitle, Titles};
use craft_ui::testing::{Fixture, Frames, pointer, trial};
use egui::{Pos2, Rect, Vec2};
use std::cell::Cell;
use std::rc::Rc;

// A minimized group shows its header alone: its body does not run, so it leaves no node and nothing a press could
// reach under the groups below it. Expanded, the same body shows.
#[trial]
fn a_minimized_group_runs_no_body() {
    let body = |minimized: bool| {
        let runs = Rc::new(Cell::new(0));
        let counted = Rc::clone(&runs);
        let panels = vec![PanelTitle::new(PanelKey::new(1), "Color")];
        let mut fixture = Fixture::new(move |ui| {
            let group = DockGroup::new(1usize, Titles::from_content(panels.clone()), panels[0].key);
            let group = if minimized { group.minimized() } else { group };
            let counted = Rc::clone(&counted);
            group.show_at(ui, Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(240.0, 200.0)), move |ui, _| {
                counted.set(counted.get() + 1);
                Button::new("Body button").show(ui);
            });
        });
        fixture.idle(4);
        let found = fixture.by_label("Body button").is_some();
        (runs.get(), found)
    };
    let (runs, found) = body(false);
    assert!(runs > 0 && found, "an expanded group shows its body: {runs} runs, node {found}");
    assert_eq!(body(true), (0, false), "a minimized group runs no body and leaves no node");
}

// A panel's count follows its name on its tab and in the tab's name; the shown panel's caption sits in the header
// under the tabs and above the body, and goes when another panel of the group is shown.
#[trial]
fn the_shown_panels_caption_sits_under_the_tabs_and_its_count_names_its_tab() {
    let shown = Rc::new(Cell::new(0usize));
    let picked = Rc::clone(&shown);
    let panels = vec![
        PanelTitle::new(PanelKey::new(1), "Comments").count(Some(3)).caption(Some("2 replies".into())),
        PanelTitle::new(PanelKey::new(2), "Pages").count(Some(9)),
    ];
    let mut fixture = Fixture::new(move |ui| {
        let group = DockGroup::new(1usize, Titles::from_content(panels.clone()), panels[picked.get()].key);
        let out = group.show_at(ui, Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(300.0, 240.0)), |ui, _| {
            Button::new("Body button").show(ui);
        });
        if let Some(key) = out.output.picked {
            picked.set(panels.iter().position(|panel| panel.key == key).unwrap_or(0));
        }
    });
    fixture.settle();
    let Some(tab) = fixture.by_label("Comments, 3") else { panic!("the tab is named with its count") };
    let Some(caption) = fixture.by_label("2 replies") else { panic!("the shown panel's caption shows") };
    let Some(body) = fixture.by_label("Body button") else { panic!("the body shows") };
    assert!(caption.rect.top() >= tab.rect.bottom() - 0.5, "the caption {:?} is under the tab {:?}", caption.rect, tab.rect);
    assert!(body.rect.top() >= caption.rect.bottom() - 0.5, "the body {:?} is under the caption {:?}", body.rect, caption.rect);
    let Some(pages) = fixture.by_label("Pages, 9") else { panic!("the other tab is named with its count") };
    fixture.click(&pages).settle();
    assert_eq!(shown.get(), 1, "the click shows Pages");
    assert!(fixture.by_label("2 replies").is_none(), "Comments' caption goes with it");
}

// A titled group shows the shown panel's name as a heading with its count and a close button, not a tab strip: the
// panel's name is not cut to a tab's width, and the close button closes the shown panel.
#[trial]
fn a_titled_group_shows_the_panel_title_and_a_close_button_instead_of_tabs() {
    let closed = Rc::new(Cell::new(false));
    let seen = Rc::clone(&closed);
    let panels = vec![PanelTitle::new(PanelKey::new(1), "Accessibility Checker").closable(true), PanelTitle::new(PanelKey::new(2), "Pages")];
    let mut fixture = Fixture::new(move |ui| {
        let out = DockGroup::new(1usize, Titles::from_content(panels.clone()), panels[0].key).titled().closable().show_at(
            ui,
            Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(300.0, 240.0)),
            |ui, _| {
                Button::new("Body button").show(ui);
            },
        );
        if out.output.closed.contains(&panels[0].key) {
            seen.set(true);
        }
    });
    fixture.settle();
    let title = fixture
        .by_role(craft_ui::contract::Role::LABEL)
        .into_iter()
        .find(|node| fixture.tree().name_of(node.node) == Some("Accessibility Checker"))
        .expect("the title shows whole");
    assert!(title.rect.left() > 10.0, "the title clears the panel edge");
    assert!(fixture.by_label("Pages").is_none(), "no tab for the other panel");
    let Some(close) = fixture.by_label("Close Accessibility Checker") else { panic!("a close button shows") };
    fixture.click(&close).settle();
    assert!(closed.get(), "it closes the shown panel");
}

// A titled header has no tab row whose empty room drags the group, so its own empty room does, title included, as a
// window's title bar does: a drag there moves the group and a double click minimizes it. A click there starts no drag,
// and a press on the header's buttons keeps its own meaning.
#[trial]
fn a_titled_headers_empty_room_drags_the_group() {
    #[derive(Default)]
    struct Seen {
        drags: Cell<u32>,
        toggles: Cell<u32>,
        closes: Cell<u32>,
        backs: Cell<u32>,
    }
    let seen = Rc::new(Seen::default());
    let out = Rc::clone(&seen);
    let panels = vec![PanelTitle::new(PanelKey::new(1), "Organize").closable(true)];
    let mut fixture = Fixture::new(move |ui| {
        let backs = Rc::clone(&out);
        let shown = DockGroup::new(1usize, Titles::from_content(panels.clone()), panels[0].key)
            .titled()
            .closable()
            .extra(move |ui, _| {
                if Button::new("Back").show(ui).clicked() {
                    backs.backs.set(backs.backs.get() + 1);
                }
            })
            .show_at(ui, Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(300.0, 240.0)), |ui, _| {
                Button::new("Body button").show(ui);
            });
        let output = &shown.output;
        out.drags.set(out.drags.get() + u32::from(output.drag_started));
        out.toggles.set(out.toggles.get() + u32::from(output.toggle_minimized));
        out.closes.set(out.closes.get() + u32::try_from(output.closed.len()).unwrap_or(u32::MAX));
    });
    fixture.settle();
    let title = fixture
        .by_role(craft_ui::contract::Role::LABEL)
        .into_iter()
        .find(|node| fixture.tree().name_of(node.node) == Some("Organize"))
        .expect("the title shows");
    let Some(close) = fixture.by_label("Close Organize") else { panic!("a close button shows") };
    let Some(back) = fixture.by_label("Back") else { panic!("the host's header button shows") };
    let grip = fixture.by_label("Move tab group").expect("the drag band shows").rect;
    // The empty room between the host's button and the end parts.
    let gap = Pos2::new((back.rect.right() + close.rect.left()) / 2.0, title.rect.center().y);
    assert!(gap.x > back.rect.right() && gap.x < close.rect.left() && gap.x < grip.left(), "the point {gap:?} is the header's own room");

    fixture.click(&title).settle();
    assert_eq!(seen.drags.get(), 0, "a click on the title starts no drag");
    for (from, what) in [(title.rect.center(), "title"), (gap, "empty room")] {
        let before = seen.drags.get();
        fixture.drag_at(from, Vec2::new(60.0, 40.0)).settle();
        assert!(seen.drags.get() > before, "a drag from the {what} drags the group");
    }
    let before = seen.drags.get();
    for button in [&close, &back] {
        fixture.drag(button, Vec2::new(60.0, 40.0)).settle();
    }
    assert_eq!(seen.drags.get(), before, "a drag from a header button drags nothing");
    let backs = seen.backs.get();
    fixture.click(&back).settle();
    assert!(seen.backs.get() > backs, "the host's header button still takes its click");

    let toggles = seen.toggles.get();
    fixture.click_at(gap).click_at(gap).settle();
    assert!(seen.toggles.get() > toggles, "a double click on the empty room minimizes the group");
    assert_eq!(seen.closes.get(), 0, "nothing but the close button closes the panel");
    fixture.click(&close).settle();
    assert!(seen.closes.get() > 0, "the close button still closes it");
}

#[trial]
fn tab_follows_the_centered_headers_controls_in_reading_order() {
    use craft_ui::runtime::env::Direction;
    use egui::{Key, Modifiers};

    for direction in [Direction::Ltr, Direction::Rtl] {
        for menu_at_start in [false, true] {
            let key = PanelKey::new(1);
            let mut fixture = Fixture::new(move |ui| {
                let panels = Titles::from_content(vec![PanelTitle::new(key, "Pages").closable(true)]);
                DockGroup::new(1usize, panels, key)
                    .centered_title()
                    .closable()
                    .menu(panel_rows)
                    .menu_at_start(menu_at_start)
                    .extra(|ui, _| {
                        Button::new("Filter").show(ui);
                    })
                    .show_at(ui, Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(400.0, 240.0)), |ui, _| {
                        Button::new("Body action").show(ui);
                    });
            });
            fixture.direction(direction).settle();

            let order = if menu_at_start {
                ["Panel Menu", "Filter", "Move tab group", "Close Pages", "Body action"]
            } else {
                ["Filter", "Move tab group", "Panel Menu", "Close Pages", "Body action"]
            };
            let stops = order.map(|name| fixture.by_label(name).unwrap_or_else(|| panic!("missing focus stop {name}")));
            let reading_x = |rect: Rect| if direction.is_rtl() { -rect.center().x } else { rect.center().x };
            assert!(stops[..4].windows(2).all(|pair| reading_x(pair[0].rect) < reading_x(pair[1].rect)));
            for (name, stop) in order.iter().zip(&stops) {
                fixture.key(Key::Tab, Modifiers::NONE).idle(1);
                assert_eq!(fixture.tree().focused_key(), stop.node, "Tab should reach {name} ({direction:?}, menu at start: {menu_at_start})");
            }
            for (name, stop) in order[..4].iter().zip(&stops[..4]).rev() {
                fixture.key(Key::Tab, Modifiers::SHIFT).idle(1);
                assert_eq!(fixture.tree().focused_key(), stop.node, "Shift+Tab should reach {name} ({direction:?}, menu at start: {menu_at_start})");
            }
        }
    }
}

#[trial]
fn accesskit_reads_centered_header_parts_from_start_to_end() {
    use craft_ui::contract::Role;
    use craft_ui::runtime::env::Direction;

    for direction in [Direction::Ltr, Direction::Rtl] {
        for menu_at_start in [false, true] {
            let key = PanelKey::new(1);
            let mut fixture = Fixture::new(move |ui| {
                let panels = Titles::from_content(vec![PanelTitle::new(key, "Pages").closable(true)]);
                DockGroup::new(1usize, panels, key).centered_title().closable().menu(panel_rows).menu_at_start(menu_at_start).show_at(
                    ui,
                    Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(400.0, 240.0)),
                    |_, _| (),
                );
            });
            fixture.direction(direction).settle();

            let expected =
                if menu_at_start { ["Panel Menu", "Move tab group", "Close Pages"] } else { ["Move tab group", "Panel Menu", "Close Pages"] };
            let pane =
                fixture.by_role(Role::TAB_PANEL).into_iter().find(|pane| fixture.tree().name_of(pane.node) == Some("Pages")).expect("the Pages pane");
            let buttons = fixture.by_role(Role::BUTTON).into_iter().map(|button| button.node).collect::<Vec<_>>();
            let tree = fixture.tree();
            let names = tree
                .seen_children_of(pane.node)
                .into_iter()
                .filter(|node| buttons.contains(node))
                .filter_map(|node| tree.name_of(node))
                .collect::<Vec<_>>();
            assert_eq!(names, expected, "{direction:?}, menu at start: {menu_at_start}");
        }
    }
}

#[trial]
fn a_centered_heading_moves_below_controls_when_its_title_alone_would_fit() {
    use craft_ui::contract::Role;
    use craft_ui::docking::PanelDocument;

    let key = PanelKey::new(1);
    for (remaining, below) in [(42.0, true), (180.0, false)] {
        let mut fixture = Fixture::new(move |ui| {
            let panels = Titles::from_content(vec![
                PanelTitle::new(key, "Pages").closable(true).documents(vec![PanelDocument::new(1, "Review.pdf").shown(true)]).count(Some(12)),
            ]);
            DockGroup::new(1usize, panels, key)
                .centered_title()
                .closable()
                .menu(panel_rows)
                .extra(move |ui, _| {
                    Button::new("Filter").show(ui);
                    ui.add_space(ui.available_width() - remaining);
                })
                .show_at(ui, Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(400.0, 240.0)), |ui, _| {
                    Button::new("Body action").show(ui);
                });
        });
        fixture.settle();

        let label = |name| fixture.by_role(Role::LABEL).into_iter().find(|node| fixture.tree().name_of(node.node) == Some(name)).expect(name).rect;
        let filter = fixture.by_label("Filter").expect("the host control").rect;
        let body = fixture.by_label("Body action").expect("the panel body").rect;
        for name in ["Pages", "Review.pdf", "12"] {
            let text = label(name);
            assert!(text.is_positive() && text.bottom() <= body.top(), "the header has room to show {name}");
            assert_eq!(text.top() >= filter.bottom(), below, "{name} at {text:?}, Filter at {filter:?}, with {remaining}pt on the first line");
            assert!(fixture.texts().iter().any(|run| run.text == name && !run.elided), "{name} is shown in full");
        }
        assert!(label("Pages").right() < label("Review.pdf").left() && label("Review.pdf").right() < label("12").left());
    }
}

#[trial]
fn a_centered_header_keeps_its_panel_name_when_host_controls_fill_the_line() {
    use craft_ui::contract::Role;
    use craft_ui::layout_components::Row;
    use craft_ui::runtime::env::Direction;

    const TITLE: &str = "Accessibility Checker";
    let key = PanelKey::new(1);
    let group = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(210.0, 240.0));
    for direction in [Direction::Ltr, Direction::Rtl] {
        let mut fixture = Fixture::new(move |ui| {
            let panels = Titles::from_content(vec![PanelTitle::new(key, TITLE).closable(true)]);
            DockGroup::new(1usize, panels, key)
                .centered_title()
                .closable()
                .menu(panel_rows)
                .extra(|ui, _| {
                    Row::new().fill_width().show(ui, |ui, _| {
                        Button::new("Filter").show(ui);
                    });
                })
                .show_at(ui, group, |ui, _| {
                    Button::new("Body action").show(ui);
                });
        });
        fixture.direction(direction).settle();

        let named = |role| {
            fixture.by_role(role).into_iter().find(|node| fixture.tree().name_of(node.node) == Some(TITLE)).expect("the panel has its full name")
        };
        let pane = named(Role::TAB_PANEL).rect;
        let title = named(Role::LABEL).rect;
        assert!(title.is_positive() && pane.contains_rect(title), "the title has room inside the panel");
        assert!(fixture.texts().iter().any(|run| run.text == TITLE && !run.elided), "the full name is visible on the second line");
        for label in ["Filter", "Move tab group", "Panel Menu", "Close Accessibility Checker"] {
            let control = fixture.by_label(label).expect(label).rect;
            assert!(control.bottom() <= title.top(), "the title is below {label}");
        }
        let body = fixture.by_label("Body action").expect("the panel body is still available").rect;
        assert!(title.bottom() <= body.top(), "the title is above the panel body");
    }
}

// A floating window of a quick-action strip is a bare grip on top: no menu, float or close action, and no column
// arrow, as production's floating toolbar is a rounded strip with grip dots.
#[trial]
fn a_grip_window_shows_a_grip_and_no_title_actions() {
    use craft_ui::docking::{FloatingGroup, WindowColumn};
    let grip = Rc::new(Cell::new(false));
    let seen = Rc::clone(&grip);
    let mut fixture = Fixture::new(move |ui| {
        let group = FloatingGroup::new("Quick tools", Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(60.0, 200.0)))
            .column(WindowColumn::expanded(craft_behavior::dock::DockEdge::Start))
            .grip(seen.get());
        let _ = group.show_group(ui, |ui, _| {
            Button::new("Select").show(ui);
        });
    });
    fixture.settle();
    let actions = |fixture: &Fixture| ["Close", "Panel Menu", "Float"].iter().filter(|name| fixture.by_label(name).is_some()).count();
    assert!(actions(&fixture) > 0, "an ordinary floating window shows its title actions");
    grip.set(true);
    fixture.settle();
    assert_eq!(actions(&fixture), 0, "a grip window shows none");
    assert!(fixture.by_label("Select").is_some(), "the body stays");
}

// A grip title row draws no rule under it, so the window keeps no band for one: its body starts the rule's width
// (a point or more) higher than an ordinary window's, whose rule takes a band of its own.
#[trial]
fn a_grip_window_keeps_no_band_for_a_title_rule() {
    use craft_ui::docking::{FloatingGroup, WindowColumn};
    let body_top = |grip: bool| {
        let mut fixture = Fixture::new(move |ui| {
            let group = FloatingGroup::new("Quick tools", Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(120.0, 200.0)))
                .column(WindowColumn::expanded(craft_behavior::dock::DockEdge::Start))
                .grip(grip);
            let _ = group.show_group(ui, |ui, _| {
                Button::new("Select").show(ui);
            });
        });
        fixture.settle();
        fixture.by_label("Select").map_or(f32::NAN, |button| button.rect.top())
    };
    let (ruled, grip) = (body_top(false), body_top(true));
    assert!(ruled - grip >= 0.5, "the grip window's body ({grip}) starts above the ruled window's ({ruled})");
}

// A toolbar's marked grip is a handle (photocraft#16467): the grab cursor over it and grabbing while it is held, as
// the grips of a collapsed column show. An unmarked band and a grip that does not move keep the plain arrow.
#[trial]
fn a_marked_grip_shows_the_grab_cursor() {
    let strip = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(60.0, 16.0));
    for (ticks, movable) in [(true, true), (false, true), (true, false)] {
        let mut frames = Frames::new();
        let mut show = |ui: &mut egui::Ui| {
            GroupGrip::new(DragUnit::Group(1usize), PanelKey::new(1)).ticks(ticks).movable(movable).show_at(ui, strip);
        };
        frames.frame(vec![], &mut show);
        frames.frame(vec![pointer::moved(strip.center())], &mut show);
        frames.frame(vec![], &mut show);
        let (over, held) = if ticks && movable {
            (egui::CursorIcon::Grab, egui::CursorIcon::Grabbing)
        } else {
            (egui::CursorIcon::Default, egui::CursorIcon::Default)
        };
        assert_eq!(frames.cursor_icon(), over, "over the grip (ticks {ticks}, movable {movable})");
        frames.frame(vec![pointer::press(strip.center())], &mut show);
        frames.frame(vec![], &mut show);
        assert_eq!(frames.cursor_icon(), held, "the grip held (ticks {ticks}, movable {movable})");
    }
}

// A panel's toggle command marks its tab (the marker dot) as it marks the panel's rail button. The marks resolve
// outside the memoized tab row and join its key, so a mark that comes or goes repaints the settled row.
#[trial]
fn a_tab_mark_change_repaints_the_tab_row() {
    use craft_ui::runtime::commands::{CommandRef, CommandState, EditCommands};
    let command: CommandRef = EditCommands::Undo.into();
    let panels = vec![PanelTitle::new(PanelKey::new(1), "Brushes").command(Some(command.clone())), PanelTitle::new(PanelKey::new(2), "Swatches")];
    let mut fixture = Fixture::new(move |ui| {
        let group = DockGroup::new(1usize, Titles::from_content(panels.clone()), panels[1].key);
        group.show_at(ui, Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(400.0, 200.0)), |_, _| {});
    });
    let width = |fixture: &mut Fixture| fixture.by_label("Brushes").map_or(0.0, |tab| tab.rect.width());
    fixture.settle();
    let plain = width(&mut fixture);
    fixture.command_state(command.clone(), CommandState::new().checked(false).marked(true)).settle();
    let marked = width(&mut fixture);
    assert!(marked > plain, "the mark's dot widens the settled tab: {plain} then {marked}");
    fixture.command_state(command, CommandState::new().checked(false)).settle();
    let cleared = width(&mut fixture);
    assert!((cleared - plain).abs() < 0.5, "the tab loses its dot again: {plain} then {cleared}");
}
