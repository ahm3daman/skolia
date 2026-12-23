//! S4 spike: does egui_dock 0.14 give tabs and split, and does a second native window take the pen
//! and draw with the app's ink pipeline? `--check` screenshots both windows and prints pixel counts.
//! Throwaway code. See docs/spikes/s4-docking-window.md.

mod ink_state {
    use std::sync::{Arc, OnceLock};

    use eframe::wgpu;

    pub struct Mesh {
        pub corners: Vec<[f32; 2]>,
        pub buffer: OnceLock<wgpu::Buffer>,
    }

    impl Mesh {
        pub fn of(line: &[ink::Node]) -> Arc<Self> {
            Arc::new(Self {
                corners: ink::triangles(line),
                buffer: OnceLock::new(),
            })
        }
    }
}

// The app's own pipeline, unchanged.
#[allow(dead_code)]
#[path = "../../../crates/app/src/ui/ink_gpu.rs"]
mod ink_gpu;

use eframe::egui::{self, Color32, Pos2, Rect};
use egui_dock::{DockArea, DockState, NodeIndex, SurfaceIndex, TabViewer};
use ink::{Brush, Kind, Sample};

#[derive(Default)]
struct Sheet {
    strokes: Vec<(Brush, Vec<Sample>)>,
    live: Vec<Sample>,
    /// Pen events, those with a pressure, and the last pressure.
    touches: usize,
    pressed: usize,
    force: f32,
}

impl Sheet {
    fn show(&mut self, ui: &mut egui::Ui, check: bool) {
        ui.label(format!(
            "pen events {}, with pressure {}, last {:.2}",
            self.touches, self.pressed, self.force
        ));
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, egui::Sense::drag());
        ui.painter().rect_filled(rect, 0.0, Color32::WHITE);
        let black = Rect::from_min_size(rect.min + egui::vec2(20.0, 20.0), egui::vec2(60.0, 60.0));
        ui.painter().rect_filled(black, 0.0, Color32::BLACK);

        let local = |p: Pos2| (p.x - rect.min.x, p.y - rect.min.y);
        let (events, time) = ui.input(|i| (i.events.clone(), i.time));
        for event in &events {
            if let egui::Event::Touch {
                pos, force, phase, ..
            } = *event
            {
                if !rect.contains(pos) {
                    continue;
                }
                self.touches += 1;
                let Some(force) = force.filter(|f| *f > 0.0) else {
                    continue;
                };
                self.pressed += 1;
                self.force = force;
                if phase == egui::TouchPhase::Move || phase == egui::TouchPhase::Start {
                    let (x, y) = local(pos);
                    self.live.push(Sample {
                        x,
                        y,
                        pressure: force,
                        time,
                    });
                }
            }
        }
        let mouse = self.live.is_empty() && response.dragged() && self.touches == 0;
        if let Some((x, y)) = response.interact_pointer_pos().filter(|_| mouse).map(local) {
            self.live.push(Sample {
                x,
                y,
                pressure: 0.5,
                time,
            });
        }
        if response.drag_stopped() && !self.live.is_empty() {
            let brush = Brush::new(Kind::Pen, [200, 0, 0]);
            self.strokes.push((brush, std::mem::take(&mut self.live)));
        }

        let mut draws = Vec::new();
        let mut push = |brush: &Brush, samples: &[Sample], blend| {
            let [r, g, b] = brush.color.map(|c| f32::from(c) / 255.0);
            let a = brush.opacity;
            draws.push(ink_gpu::Draw {
                mesh: ink_state::Mesh::of(&ink::centerline(brush, samples)),
                color: [r * a, g * a, b * a, a],
                blend,
            });
        };
        for (brush, samples) in &self.strokes {
            push(brush, samples, ink_gpu::Blend::Normal);
        }
        if !self.live.is_empty() {
            let brush = Brush::new(Kind::Pen, [200, 0, 0]);
            push(&brush, &self.live, ink_gpu::Blend::Normal);
        }
        if check {
            let line = |y: f32| {
                [0.0, 200.0].map(|x| Sample {
                    x,
                    y,
                    pressure: 0.5,
                    time: 0.0,
                })
            };
            let marker = Brush {
                width: 20.0,
                ..Brush::new(Kind::Marker, [255, 214, 10])
            };
            push(&marker, &line(50.0), ink_gpu::Blend::Multiply);
            let pen = Brush {
                width: 8.0,
                ..Brush::new(Kind::Pen, [200, 0, 0])
            };
            push(&pen, &line(110.0), ink_gpu::Blend::Normal);
        }
        let screen = ui.ctx().screen_rect();
        let (w, h) = (screen.width() / 2.0, screen.height() / 2.0);
        let transform = [
            [1.0 / w, 0.0, rect.min.x / w - 1.0],
            [0.0, -1.0 / h, 1.0 - rect.min.y / h],
        ];
        ink_gpu::paint(&ui.painter().with_clip_rect(rect), screen, transform, draws);
    }
}

struct Panes<'a> {
    sheets: &'a mut [Sheet; 3],
    check: bool,
}

impl TabViewer for Panes<'_> {
    type Tab = usize;
    fn title(&mut self, tab: &mut usize) -> egui::WidgetText {
        ["Page", "Notebook"][*tab].into()
    }
    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut usize) {
        self.sheets[*tab].show(ui, self.check);
    }
    fn closeable(&mut self, _tab: &mut usize) -> bool {
        false
    }
}

struct App {
    dock: DockState<usize>,
    /// Page, notebook, and the second window's.
    sheets: [Sheet; 3],
    second: bool,
    check: bool,
    frames: u32,
    reported: u32,
}

/// How many pixels are about `rgb`.
fn count(image: &egui::ColorImage, rgb: [u8; 3]) -> usize {
    let near = |p: &Color32| {
        [p.r(), p.g(), p.b()]
            .iter()
            .zip(rgb)
            .all(|(a, b)| a.abs_diff(b) < 30)
    };
    image.pixels.iter().filter(|p| near(p)).count()
}

impl App {
    /// Asks this window for a screenshot, and prints what is in it when it comes.
    fn check_window(&mut self, ctx: &egui::Context, name: &str) {
        if self.frames == 20 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = shot {
            println!(
                "{name}: {:?} px, pen red {}, marker on paper {}, black {}",
                image.size,
                count(&image, [200, 0, 0]),
                count(&image, [255, 230, 108]),
                count(&image, [0, 0, 0]),
            );
            self.reported += 1;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;
        egui::TopBottomPanel::top("bar").show(ctx, |ui| {
            ui.checkbox(
                &mut self.second,
                "second window (drag it to another monitor)",
            );
        });
        DockArea::new(&mut self.dock).show(
            ctx,
            &mut Panes {
                sheets: &mut self.sheets,
                check: self.check,
            },
        );
        if self.check {
            self.check_window(ctx, "main");
        }
        if self.second {
            let builder = egui::ViewportBuilder::default()
                .with_title("S4 second window")
                .with_inner_size([420.0, 500.0]);
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("second"),
                builder,
                |ctx, class| {
                    if class == egui::ViewportClass::Embedded {
                        println!("NOT a native window");
                    }
                    egui::CentralPanel::default()
                        .show(ctx, |ui| self.sheets[2].show(ui, self.check));
                    if self.check {
                        self.check_window(ctx, "second");
                    }
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.second = false;
                    }
                },
            );
        }
        if self.check {
            if ctx.input(|i| i.time) > 12.0 {
                println!("frames {}, windows reported {}", self.frames, self.reported);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }
}

fn main() -> eframe::Result {
    let check = std::env::args().any(|a| a == "--check");
    let mut options = eframe::NativeOptions::default();
    options.wgpu_options.power_preference = eframe::wgpu::PowerPreference::LowPower;
    options.depth_buffer = ink_gpu::DEPTH_BITS;
    options.multisampling = ink_gpu::SAMPLES;
    eframe::run_native(
        "S4 docking and second window",
        options,
        Box::new(move |cc| {
            ink_gpu::install(cc.wgpu_render_state.as_ref().ok_or("no wgpu")?);
            let mut dock = DockState::new(vec![0]);
            dock.split(
                (SurfaceIndex::main(), NodeIndex::root()),
                egui_dock::Split::Right,
                0.5,
                egui_dock::Node::leaf(1),
            );
            Ok(Box::new(App {
                dock,
                sheets: Default::default(),
                second: check,
                check,
                frames: 0,
                reported: 0,
            }))
        }),
    )
}
