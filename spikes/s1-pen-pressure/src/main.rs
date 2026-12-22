//! S1 spike: does egui expose Huion pen pressure/tilt/barrel, and if not, does the
//! WM_POINTER + GetPointerPenInfo fallback work? Also measures event-to-paint latency.
//! Throwaway spike code. See docs/spikes/s1-pen-pressure.md.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::rc::Rc;
use std::time::Instant;

use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::Pointer::{
    GetPointerPenInfo, GetPointerType, POINTER_FLAG_INCONTACT, POINTER_PEN_INFO,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    PEN_FLAG_BARREL, PEN_MASK_PRESSURE, PEN_MASK_TILT_X, PEN_MASK_TILT_Y, POINTER_INPUT_TYPE,
    PT_PEN, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_POINTERDOWN, WM_POINTERUP, WM_POINTERUPDATE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

const MAX_LATENCY_SAMPLES: usize = 1000;

/// One raw pen sample pulled out of WM_POINTER by the subclass proc.
/// This is the fallback path: egui/winit does not expose tilt or the barrel
/// button at all (confirmed by reading winit 0.30.13's source, see the doc).
struct WmSample {
    t_recv: Instant,
    elapsed_ms: f64,
    pressure: Option<f32>, // normalized 0..1 (raw POINTER_PEN_INFO.pressure is 0..1024)
    tilt_x: Option<i32>,
    tilt_y: Option<i32>,
    barrel: bool,
    in_contact: bool, // false while hovering: tip is not touching the tablet
    history_count: u32,
    x: f32,
    y: f32,
    pen_mask: u32,
    pen_flags: u32,
    down: bool,
    up: bool,
}

/// Shared between the win32 subclass proc (runs on the UI thread, synchronously,
/// before winit's own wndproc) and the egui App. Single-threaded by construction,
/// so a RefCell is enough; no locking needed.
struct Shared {
    start: Instant,
    pending: Vec<WmSample>,
    ctx: egui::Context,
    /// What a held pen button might send instead of the barrel flag, one line each.
    events: Vec<String>,
    /// The pen's last button bits and flags, so only changes are noted.
    pen_bits: (u32, u32),
}

impl Shared {
    fn note(&mut self, what: String) {
        let ms = self.start.elapsed().as_millis();
        self.events.push(format!("{ms} {what}"));
        self.ctx.request_repaint();
    }
}

/// A key or mouse button message in words; the driver may send either for a pen button.
fn message_name(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<String> {
    let name = match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let repeat = (lparam.0 >> 30) & 1;
            return Some(format!("key down vk=0x{:02X} repeat={repeat}", wparam.0));
        }
        WM_KEYUP | WM_SYSKEYUP => return Some(format!("key up vk=0x{:02X}", wparam.0)),
        WM_LBUTTONDOWN => "mouse left down",
        WM_LBUTTONUP => "mouse left up",
        WM_RBUTTONDOWN => "mouse right down",
        WM_RBUTTONUP => "mouse right up",
        WM_MBUTTONDOWN => "mouse middle down",
        WM_MBUTTONUP => "mouse middle up",
        WM_XBUTTONDOWN => "mouse side button down",
        WM_XBUTTONUP => "mouse side button up",
        _ => return None,
    };
    Some(name.to_owned())
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uidsubclass: usize,
    dwrefdata: usize,
) -> LRESULT {
    if let Some(what) = message_name(msg, wparam, lparam).filter(|_| dwrefdata != 0) {
        let shared = &*(dwrefdata as *const RefCell<Shared>);
        if let Ok(mut b) = shared.try_borrow_mut() {
            b.note(what);
        }
    }
    if dwrefdata != 0 && matches!(msg, WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP) {
        let shared = &*(dwrefdata as *const RefCell<Shared>);
        let t_recv = Instant::now();
        // GET_POINTERID_WPARAM: low word of wParam.
        let pointer_id = (wparam.0 & 0xFFFF) as u32;
        let mut ptype = POINTER_INPUT_TYPE(0);
        if GetPointerType(pointer_id, &mut ptype).is_ok() && ptype == PT_PEN {
            let mut info = POINTER_PEN_INFO::default();
            if GetPointerPenInfo(pointer_id, &mut info).is_ok() {
                let mut pt: POINT = info.pointerInfo.ptPixelLocation;
                let _ = ScreenToClient(hwnd, &mut pt);
                let mask = info.penMask;
                let pressure = if mask & PEN_MASK_PRESSURE != 0 {
                    Some((info.pressure.min(1024) as f32) / 1024.0)
                } else {
                    None
                };
                let tilt_x = (mask & PEN_MASK_TILT_X != 0).then_some(info.tiltX);
                let tilt_y = (mask & PEN_MASK_TILT_Y != 0).then_some(info.tiltY);
                let barrel = info.penFlags & PEN_FLAG_BARREL != 0;
                let in_contact = info.pointerInfo.pointerFlags.0 & POINTER_FLAG_INCONTACT.0 != 0;

                let mut b = shared.borrow_mut();
                let elapsed_ms = b.start.elapsed().as_secs_f64() * 1000.0;
                let ctx = b.ctx.clone();
                // Buttons 1 to 5 of the pointer (0x10 to 0x100) and the pen's own flags.
                let bits = (info.pointerInfo.pointerFlags.0 & 0x1F0, info.penFlags);
                if bits != b.pen_bits {
                    b.pen_bits = bits;
                    b.note(format!(
                        "pen buttons=0x{:03X} pen_flags=0x{:X}",
                        bits.0, bits.1
                    ));
                }
                b.pending.push(WmSample {
                    t_recv,
                    elapsed_ms,
                    pressure,
                    tilt_x,
                    tilt_y,
                    barrel,
                    in_contact,
                    history_count: info.pointerInfo.historyCount,
                    x: pt.x as f32,
                    y: pt.y as f32,
                    pen_mask: mask,
                    pen_flags: info.penFlags,
                    down: msg == WM_POINTERDOWN,
                    up: msg == WM_POINTERUP,
                });
                drop(b);
                ctx.request_repaint();
            }
        }
        // PT_MOUSE / PT_TOUCH / PT_TOUCHPAD fall straight through: this is the
        // graceful-degradation path for mouse/trackpad, handled entirely by
        // winit's own WM_POINTER handling -> egui::Event::Touch / PointerButton.
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

struct Stroke {
    points: Vec<(egui::Pos2, f32)>, // (pos, width)
}

struct App {
    shared: Rc<RefCell<Shared>>,
    samples_log: BufWriter<File>,
    latency_log: BufWriter<File>,
    events_log: BufWriter<File>,
    recent_events: VecDeque<String>,

    pen_strokes: Vec<Stroke>,
    pen_active: bool, // tip in contact, i.e. actually drawing (not hovering)
    other_strokes: Vec<Stroke>,
    touch_active: bool,
    mouse_drawing: bool,

    // separate ring buffers: wm_pointer latency is a real event-to-paint
    // measurement; egui_* latency is only update()'s own duration (see doc).
    latencies_wm: VecDeque<f64>,
    latencies_egui: VecDeque<f64>,
    last_source: &'static str,
    last_pressure: Option<f32>,
    last_tilt: Option<(i32, i32)>,
    last_barrel: bool,
    last_history_count: u32,
    close_at: Option<Instant>,
}

fn width_from_pressure(p: Option<f32>) -> f32 {
    1.0 + p.unwrap_or(0.5) * 10.0
}

fn percentiles(deque: &VecDeque<f64>) -> Option<(f64, f64, usize)> {
    if deque.is_empty() {
        return None;
    }
    let mut v: Vec<f64> = deque.iter().copied().collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    Some((p(0.50), p(0.95), v.len()))
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let hwnd = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as *mut _),
            _ => {
                eprintln!("[s1] could not obtain a Win32 HWND; WM_POINTER fallback disabled");
                HWND(std::ptr::null_mut())
            }
        };

        let shared = Rc::new(RefCell::new(Shared {
            start: Instant::now(),
            pending: Vec::new(),
            ctx: cc.egui_ctx.clone(),
            events: Vec::new(),
            pen_bits: (0, 0),
        }));

        if !hwnd.is_invalid() {
            let refdata = Rc::into_raw(shared.clone()) as usize; // intentionally leaked: lives for process lifetime
            let ok = unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), 1, refdata) };
            if !ok.as_bool() {
                eprintln!("[s1] SetWindowSubclass failed; WM_POINTER fallback disabled");
            }
        }

        // Each run overwrites the CSVs (truncate, not append) so timestamps and
        // percentiles in one file always belong to one session. Rename the files
        // between runs if you want to keep more than the latest.
        let samples_log = open_csv(
            "samples.csv",
            "timestamp_ms,device_type,pressure,tilt_x,tilt_y,barrel_button,x,y,source,in_contact,pen_mask_raw,pen_flags_raw,history_count\n",
        );
        let latency_log = open_csv("latency.csv", "timestamp_ms,source,latency_ms\n");

        let close_at = std::env::var("S1_AUTO_CLOSE_SECS")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .map(|secs| Instant::now() + std::time::Duration::from_secs(secs));

        Self {
            shared,
            samples_log,
            latency_log,
            events_log: open_csv("events.csv", "timestamp_ms event\n"),
            recent_events: VecDeque::new(),
            pen_strokes: Vec::new(),
            pen_active: false,
            other_strokes: Vec::new(),
            touch_active: false,
            mouse_drawing: false,
            latencies_wm: VecDeque::with_capacity(MAX_LATENCY_SAMPLES),
            latencies_egui: VecDeque::with_capacity(MAX_LATENCY_SAMPLES),
            last_source: "none",
            last_pressure: None,
            last_tilt: None,
            last_barrel: false,
            last_history_count: 0,
            close_at,
        }
    }

    fn elapsed_ms(&self) -> f64 {
        self.shared.borrow().start.elapsed().as_secs_f64() * 1000.0
    }

    #[allow(clippy::too_many_arguments)]
    fn log_sample(
        &mut self,
        t_ms: f64,
        device_type: &str,
        pressure: Option<f32>,
        tilt_x: Option<i32>,
        tilt_y: Option<i32>,
        barrel: bool,
        x: f32,
        y: f32,
        source: &str,
        in_contact: bool,
        pen_mask: u32,
        pen_flags: u32,
        history_count: u32,
    ) {
        let p = pressure.map(|v| v.to_string()).unwrap_or_default();
        let tx = tilt_x.map(|v| v.to_string()).unwrap_or_default();
        let ty = tilt_y.map(|v| v.to_string()).unwrap_or_default();
        let _ = writeln!(
            self.samples_log,
            "{t_ms:.3},{device_type},{p},{tx},{ty},{},{x:.2},{y:.2},{source},{},{pen_mask},{pen_flags},{history_count}",
            barrel as u8,
            in_contact as u8
        );
        self.last_source = if source == "wm_pointer" {
            "wm_pointer"
        } else {
            "egui"
        };
        self.last_pressure = pressure;
        self.last_tilt = match (tilt_x, tilt_y) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        };
        self.last_barrel = barrel;
        self.last_history_count = history_count;
    }

    fn push_latency(&mut self, t_ms: f64, source: &str, latency_ms: f64) {
        let _ = writeln!(self.latency_log, "{t_ms:.3},{source},{latency_ms:.3}");
        let deque = if source == "wm_pointer" {
            &mut self.latencies_wm
        } else {
            &mut self.latencies_egui
        };
        if deque.len() >= MAX_LATENCY_SAMPLES {
            deque.pop_front();
        }
        deque.push_back(latency_ms);
    }

    fn flush_logs(&mut self) {
        let _ = self.samples_log.flush();
        let _ = self.latency_log.flush();
        let _ = self.events_log.flush();
    }
}

fn open_csv(name: &str, header: &str) -> BufWriter<File> {
    let mut f = File::create(name).unwrap_or_else(|e| panic!("could not create {name}: {e}"));
    let _ = f.write_all(header.as_bytes());
    BufWriter::new(f)
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let frame_start = Instant::now();
        let ppp = ctx.pixels_per_point();
        let mut pending_latency: Vec<(Instant, &'static str)> = Vec::new();

        // --- Path 1: WM_POINTER fallback (pen only; authoritative pressure/tilt/barrel) ---
        let wm_samples: Vec<WmSample> = {
            let mut shared = self.shared.borrow_mut();
            std::mem::take(&mut shared.pending)
        };
        for s in wm_samples {
            let pos = egui::pos2(s.x / ppp, s.y / ppp);
            // Hover (WM_POINTERUPDATE with no contact) must not extend the stroke:
            // winit/egui don't filter this for us (see doc), so we do it here.
            if s.in_contact {
                if s.down || !self.pen_active {
                    self.pen_strokes.push(Stroke { points: Vec::new() });
                }
                self.pen_active = true;
                let width = width_from_pressure(s.pressure);
                self.pen_strokes
                    .last_mut()
                    .unwrap()
                    .points
                    .push((pos, width));
            }
            if s.up {
                self.pen_active = false;
            }
            self.log_sample(
                s.elapsed_ms,
                "pen",
                s.pressure,
                s.tilt_x,
                s.tilt_y,
                s.barrel,
                s.x,
                s.y,
                "wm_pointer",
                s.in_contact,
                s.pen_mask,
                s.pen_flags,
                s.history_count,
            );
            pending_latency.push((s.t_recv, "wm_pointer"));
        }

        // --- Path 2: egui's own pointer/touch API (mouse, trackpad, touch; also carries
        // pen pressure via Event::Touch{force}, because winit forwards WM_POINTER pen
        // frames as synthetic Touch events -- see the doc for exactly what's missing). ---
        let events = ctx.input(|i| i.events.clone());
        let has_touch = events
            .iter()
            .any(|e| matches!(e, egui::Event::Touch { .. }));

        if has_touch {
            for ev in &events {
                if let egui::Event::Touch {
                    pos, phase, force, ..
                } = ev
                {
                    let pressure = *force;
                    match phase {
                        egui::TouchPhase::Start => {
                            self.other_strokes.push(Stroke { points: Vec::new() });
                            self.touch_active = true;
                        }
                        egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                            self.touch_active = false;
                        }
                        egui::TouchPhase::Move => {}
                    }
                    if self.touch_active {
                        if let Some(stroke) = self.other_strokes.last_mut() {
                            stroke.points.push((*pos, width_from_pressure(pressure)));
                        }
                    }
                    let t_ms = self.elapsed_ms();
                    self.log_sample(
                        t_ms,
                        "touch_or_pen(egui)",
                        pressure,
                        None,
                        None,
                        false,
                        pos.x * ppp,
                        pos.y * ppp,
                        "egui",
                        self.touch_active,
                        0,
                        0,
                        0,
                    );
                    // No pre-dispatch timestamp is available from egui's own API: this
                    // is update()'s own duration, not a real event-to-paint latency.
                    pending_latency.push((frame_start, "egui_touch"));
                }
            }
        } else {
            for ev in &events {
                match ev {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        ..
                    } => {
                        self.mouse_drawing = *pressed;
                        if *pressed {
                            self.other_strokes.push(Stroke { points: Vec::new() });
                        }
                        if self.mouse_drawing {
                            if let Some(stroke) = self.other_strokes.last_mut() {
                                stroke.points.push((*pos, width_from_pressure(None)));
                            }
                        }
                        let t_ms = self.elapsed_ms();
                        self.log_sample(
                            t_ms,
                            "mouse",
                            None,
                            None,
                            None,
                            false,
                            pos.x * ppp,
                            pos.y * ppp,
                            "egui",
                            self.mouse_drawing,
                            0,
                            0,
                            0,
                        );
                        pending_latency.push((frame_start, "egui_mouse"));
                    }
                    egui::Event::PointerMoved(pos) if self.mouse_drawing => {
                        if let Some(stroke) = self.other_strokes.last_mut() {
                            stroke.points.push((*pos, width_from_pressure(None)));
                        }
                        let t_ms = self.elapsed_ms();
                        self.log_sample(
                            t_ms,
                            "mouse",
                            None,
                            None,
                            None,
                            false,
                            pos.x * ppp,
                            pos.y * ppp,
                            "egui",
                            true,
                            0,
                            0,
                            0,
                        );
                        pending_latency.push((frame_start, "egui_mouse"));
                    }
                    _ => {}
                }
            }
        }

        let new_events = std::mem::take(&mut self.shared.borrow_mut().events);
        for line in new_events {
            let _ = writeln!(self.events_log, "{line}");
            self.recent_events.push_back(line);
            if self.recent_events.len() > 15 {
                self.recent_events.pop_front();
            }
        }

        egui::TopBottomPanel::top("overlay").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some((p50, p95, n)) = percentiles(&self.latencies_wm) {
                    ui.label(format!("wm_pointer latency p50={p50:.1}ms p95={p95:.1}ms (n={n})"));
                } else {
                    ui.label("wm_pointer latency: no pen samples yet");
                }
                ui.separator();
                if let Some((p50, p95, n)) = percentiles(&self.latencies_egui) {
                    ui.label(format!(
                        "egui update()-only p50={p50:.1}ms p95={p95:.1}ms (n={n}) [not real latency, see doc]"
                    ));
                }
            });
            ui.label(format!(
                "last: source={} pressure={:?} tilt={:?} barrel={} history_count={}",
                self.last_source, self.last_pressure, self.last_tilt, self.last_barrel,
                self.last_history_count
            ));
            ui.label(
                "Draw with the Huion pen (blue = WM_POINTER fallback), or mouse/trackpad (green = egui path). \
                 Data logged to samples.csv and latency.csv in this directory (overwritten each run).",
            );
            ui.separator();
            ui.label("Keys and buttons received (newest last, also in events.csv):");
            for line in &self.recent_events {
                ui.monospace(line);
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let painter = ui.painter();
            for stroke in &self.pen_strokes {
                draw_stroke(painter, stroke, egui::Color32::from_rgb(40, 110, 220));
            }
            for stroke in &self.other_strokes {
                draw_stroke(painter, stroke, egui::Color32::from_rgb(40, 170, 90));
            }
        });

        // Latency: event-received (subclass t_recv, or frame_start proxy for the
        // egui-only path) to end of this update() call -- this is the end-of-update()
        // proxy described in the task, not a GPU-present timestamp. CSV/log writes
        // happen after this point so they don't inflate the measurement.
        let frame_end = Instant::now();
        let t_ms = self.elapsed_ms();
        for (t_recv, source) in pending_latency {
            let lat_ms = (frame_end - t_recv).as_secs_f64() * 1000.0;
            self.push_latency(t_ms, source, lat_ms);
        }
        self.flush_logs();

        if let Some(close_at) = self.close_at {
            if Instant::now() >= close_at {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        // Keep the overlay's latency stats fresh even with no input.
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
}

fn draw_stroke(painter: &egui::Painter, stroke: &Stroke, color: egui::Color32) {
    for pair in stroke.points.windows(2) {
        let (p0, _w0) = pair[0];
        let (p1, w1) = pair[1];
        painter.line_segment([p0, p1], egui::Stroke::new(w1, color));
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 650.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "S1 pen pressure spike",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}
