//! A window that draws its own title bar, with `shadow::FrameShadow` around it on Wayland.
//!
//! ```sh
//! cargo run -p craft-window --features shadow --example frame_shadow
//! ```
//!
//! Drag the bar to move the window, double-click it to maximize, drag just outside the window's edge to resize.
//! The terminal says whether the window has a shadow band (only a Wayland window has one) and which renderer draws it:
//! wgpu, or eframe's OpenGL renderer with `FRAME_SHADOW_GLOW=1`.

#[cfg(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
mod demo {
    use craft_window::shadow::{self, FrameShadow, band_for};
    use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Shadow, Stroke, ViewportCommand};

    /// A window shadow as the default theme's floating window has it (`craft_theme` `WINDOW_SHADOW`); an app takes
    /// its theme's (`craft_ui` `embed::attach_frame_shadow`).
    const SHADOW: Shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(90) };
    /// The window's corner radius, in points.
    const RADIUS: u8 = 8;

    /// The window's outline: a one-pixel line, as the theme's floating window has it (`line.border`).
    const EDGE: Stroke = Stroke { width: 1.0, color: Color32::from_gray(70) };

    struct Demo {
        shadow: Option<FrameShadow>,
    }

    impl eframe::App for Demo {
        fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
            if let Some(shadow) = &self.shadow {
                shadow.input(ctx, raw);
            }
        }

        fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
            [0.0; 4]
        }

        fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
            let ctx = ui.ctx().clone();
            if let Some(shadow) = &self.shadow {
                shadow.paint(&ctx, SHADOW, CornerRadius::same(RADIUS), ui.visuals().panel_fill, Some(EDGE));
            }
            egui::Panel::top("title_bar").exact_size(36.0).show(ui, |ui| {
                let bar = ui.max_rect();
                let response = ui.interact(bar, ui.scope_id().with("drag"), Sense::click_and_drag());
                if response.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if response.double_clicked() {
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new("Frame shadow demo").strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        if ui.button("Maximize").clicked() {
                            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                        }
                    });
                });
            });
            egui::CentralPanel::default().show(ui, |ui| {
                let band = self.shadow.as_ref().map(|shadow| shadow.band(&ctx));
                ui.heading("Content");
                ui.label(match band {
                    Some(band) if band > 0.0 => format!("Shadow band: {band} points"),
                    Some(_) => "Shadow band: 0 (maximized, fullscreen or tiled)".to_owned(),
                    None => "No shadow band: not a Wayland window".to_owned(),
                });
                ui.add_space(12.0);
                ui.colored_label(Color32::LIGHT_GRAY, "Put this window over a bright one to see the shadow.");
            });
        }
    }

    pub fn main() -> eframe::Result {
        let viewport = egui::ViewportBuilder::default().with_inner_size([720.0, 480.0]).with_decorations(false);
        // wgpu, as the Craft apps draw; `FRAME_SHADOW_GLOW=1` tries eframe's OpenGL renderer.
        let renderer = if std::env::var_os("FRAME_SHADOW_GLOW").is_some() { eframe::Renderer::Glow } else { eframe::Renderer::Wgpu };
        println!("renderer: {renderer:?}");
        let options = eframe::NativeOptions { viewport: shadow::transparent(viewport), renderer, ..Default::default() };
        eframe::run_native(
            "frame-shadow-demo",
            options,
            Box::new(|cc| {
                let shadow = cc.winit_window().and_then(|window| FrameShadow::attach(window, band_for(&SHADOW)));
                println!("shadow band: {}", if shadow.is_some() { "attached" } else { "not attached (not a Wayland window)" });
                Ok(Box::new(Demo { shadow }))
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
