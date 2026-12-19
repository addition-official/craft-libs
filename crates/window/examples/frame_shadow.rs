//! Windows that draw their own title bar, each with its own `shadow::FrameShadow` around it on Wayland.
//!
//! ```sh
//! cargo run -p craft-window --features shadow --example frame_shadow
//! ```
//!
//! Drag a bar to move its window, double-click it to maximize, drag just outside a window's edge to resize. "Open
//! another window" opens a second one, as an app with a window per document has: each window keeps its own shadow and
//! rounded corners. The terminal says whether each window has a shadow band (only a Wayland window has one) and which
//! renderer draws it: wgpu, or eframe's OpenGL renderer with `FRAME_SHADOW_GLOW=1`.

#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
mod demo {
    use craft_window::shadow::{self, FrameShadow, band_for};
    use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Shadow, Stroke, ViewportCommand, ViewportId};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, Weak};
    use winit::window::Window;

    /// A window shadow as the default theme's floating window has it (`craft_theme` `WINDOW_SHADOW`); an app takes
    /// its theme's (`craft_ui` `embed::attach_frame_shadow` and `attach_window_shadow`).
    const SHADOW: Shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(90) };
    /// The window's corner radius, in points.
    const RADIUS: u8 = 8;

    /// The window's outline: a one-pixel line, as the theme's floating window has it (`line.border`).
    const EDGE: Stroke = Stroke { width: 1.0, color: Color32::from_gray(70) };

    /// The second window.
    fn second() -> ViewportId {
        ViewportId::from_hash_of("frame_shadow_second")
    }

    /// A window eframe opened, waiting for its shadow.
    type Opened = (ViewportId, Weak<Window>);

    /// Each window's shadow, the windows eframe has opened since the last pass, and the windows whose move the
    /// compositor took over, with where the pointer was.
    #[derive(Clone, Default)]
    struct Shadows {
        attached: Arc<Mutex<HashMap<ViewportId, FrameShadow>>>,
        opened: Arc<Mutex<Vec<Opened>>>,
        moved: Arc<Mutex<HashMap<ViewportId, egui::Pos2>>>,
    }

    impl Shadows {
        fn get(&self, viewport: ViewportId) -> Option<FrameShadow> {
            self.attached.lock().ok()?.get(&viewport).cloned()
        }

        /// Hands the window's move to the compositor. It keeps the press and sends no release, so egui would still
        /// hold the button and miss the next drag of the bar; the window's next input gets the release.
        fn start_move(&self, ctx: &egui::Context) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            let at = ctx.input(|i| i.pointer.latest_pos()).unwrap_or_default();
            if let Ok(mut moved) = self.moved.lock() {
                moved.insert(ctx.viewport_id(), at);
            }
        }

        /// The release the compositor kept after [`Self::start_move`], unless `raw` brings one.
        fn release_after_move(&self, raw: &mut egui::RawInput) {
            let Some(at) = self.moved.lock().ok().and_then(|mut moved| moved.remove(&raw.viewport_id)) else { return };
            let released = raw
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: false, .. }));
            if !released {
                raw.events.push(egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }

        fn attach(&self, viewport: ViewportId, window: Weak<Window>) {
            let shadow = FrameShadow::attach_weak(window, band_for(&SHADOW));
            println!("window {viewport:?}: shadow band {}", if shadow.is_some() { "attached" } else { "not attached (not a Wayland window)" });
            if let (Some(shadow), Ok(mut attached)) = (shadow, self.attached.lock()) {
                attached.insert(viewport, shadow);
            }
        }
    }

    /// eframe hands over each window it opens: the second window gets its shadow in its first pass.
    struct Hooks(Shadows);

    impl eframe::ViewportHooks for Hooks {
        fn window_attached(&self, key: eframe::ViewportWindowKey, window: Weak<Window>) {
            if key.viewport_id() != ViewportId::ROOT
                && let Ok(mut opened) = self.0.opened.lock()
            {
                opened.push((key.viewport_id(), window));
            }
        }
    }

    /// Lays each window's UI out inside its band and paints its frame, in that window's own passes.
    struct Plugin(Shadows);

    impl egui::Plugin for Plugin {
        fn debug_name(&self) -> &'static str {
            "frame_shadow_demo"
        }

        fn input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
            let opened = self.0.opened.lock().map(|mut opened| std::mem::take(&mut *opened)).unwrap_or_default();
            for (viewport, window) in opened {
                self.0.attach(viewport, window);
            }
            self.0.release_after_move(raw);
            if let Some(shadow) = self.0.get(raw.viewport_id) {
                shadow.input(ctx, raw);
            }
        }

        fn on_begin_pass(&mut self, ui: &mut egui::Ui) {
            let ctx = ui.ctx().clone();
            let viewport = ctx.viewport_id();
            let Some(shadow) = self.0.get(viewport) else { return };
            if !shadow.is_open() {
                if let Ok(mut attached) = self.0.attached.lock() {
                    attached.remove(&viewport);
                }
                return;
            }
            shadow.paint(&ctx, SHADOW, CornerRadius::same(RADIUS), ui.visuals().panel_fill, Some(EDGE));
        }
    }

    struct Demo {
        shadows: Shadows,
        second_open: Arc<AtomicBool>,
    }

    /// A window's title bar and content: `title`, its shadow band, and what the bar's Close does.
    fn window_ui(ui: &mut egui::Ui, shadows: &Shadows, title: &str, band: Option<f32>, extra: impl FnOnce(&mut egui::Ui), close: impl FnOnce()) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("title_bar").exact_size(36.0).show(ui, |ui| {
            let bar = ui.max_rect();
            let response = ui.interact(bar, ui.scope_id().with("drag"), Sense::click_and_drag());
            if response.drag_started() {
                shadows.start_move(&ctx);
            }
            if response.double_clicked() {
                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            }
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(title).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close();
                    }
                    if ui.button("Maximize").clicked() {
                        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                    }
                });
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Content");
            ui.label(match band {
                Some(band) if band > 0.0 => format!("Shadow band: {band} points"),
                Some(_) => "Shadow band: 0 (maximized, fullscreen or tiled)".to_owned(),
                None => "No shadow band: not a Wayland window".to_owned(),
            });
            ui.add_space(12.0);
            ui.colored_label(Color32::LIGHT_GRAY, "Put this window over a bright one to see the shadow.");
            ui.add_space(12.0);
            extra(ui);
        });
    }

    impl eframe::App for Demo {
        fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
            [0.0; 4]
        }

        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            let ctx = ui.ctx().clone();
            let band = self.shadows.get(ViewportId::ROOT).map(|shadow| shadow.band(&ctx));
            let second_open = self.second_open.clone();
            window_ui(
                ui,
                &self.shadows,
                "Frame shadow demo",
                band,
                |ui| {
                    let open = second_open.load(Ordering::Relaxed);
                    if ui.button(if open { "Close the other window" } else { "Open another window" }).clicked() {
                        second_open.store(!open, Ordering::Relaxed);
                    }
                },
                || ctx.send_viewport_cmd(ViewportCommand::Close),
            );
            if self.second_open.load(Ordering::Relaxed) {
                let shadows = self.shadows.clone();
                let second_open = self.second_open.clone();
                let builder = shadow::transparent(
                    egui::ViewportBuilder::default().with_title("Second window").with_inner_size([520.0, 360.0]).with_decorations(false),
                );
                ctx.show_viewport_deferred(second(), builder, move |ui, _class| {
                    let ctx = ui.ctx().clone();
                    // The main window shows the second one: it has to run again to close it.
                    let close = {
                        let ctx = ctx.clone();
                        let second_open = second_open.clone();
                        move || {
                            second_open.store(false, Ordering::Relaxed);
                            ctx.request_repaint_of(ViewportId::ROOT);
                        }
                    };
                    if ctx.input(|i| i.viewport().close_requested()) {
                        close();
                    }
                    let band = shadows.get(second()).map(|shadow| shadow.band(&ctx));
                    window_ui(ui, &shadows, "Second window", band, |_| {}, close);
                });
            }
        }
    }

    pub fn main() -> eframe::Result {
        let viewport = egui::ViewportBuilder::default().with_inner_size([720.0, 480.0]).with_decorations(false);
        // wgpu, as the Craft apps draw; `FRAME_SHADOW_GLOW=1` tries eframe's OpenGL renderer.
        let renderer = if std::env::var_os("FRAME_SHADOW_GLOW").is_some() { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu };
        println!("renderer: {renderer:?}");
        let shadows = Shadows::default();
        let options = eframe::NativeOptions {
            viewport: shadow::transparent(viewport),
            renderer,
            viewport_hooks: Some(Arc::new(Hooks(shadows.clone()))),
            ..Default::default()
        };
        eframe::run_native(
            "frame-shadow-demo",
            options,
            Box::new(move |cc| {
                if let Some(window) = cc.winit_window() {
                    shadows.attach(ViewportId::ROOT, Arc::downgrade(window));
                }
                cc.egui_ctx.add_plugin(Plugin(shadows.clone()));
                Ok(Box::new(Demo { shadows, second_open: Arc::new(AtomicBool::new(false)) }))
            }),
        )
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
fn main() -> eframe::Result {
    demo::main()
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
fn main() {
    println!("The frame shadow is for Wayland windows; this system has none.");
}
