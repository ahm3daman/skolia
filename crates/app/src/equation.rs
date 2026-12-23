//! A boxed equation on its way to LaTeX and the clipboard (F5.7, ADR-0018). The model lives on a
//! worker thread, which loads it at first use and keeps it.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::absolute;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;

use eframe::egui::{ColorImage, Context, Event, TextureHandle, TextureOptions, Vec2};
use engine::{DocHandle, EngineHandle, Progress, Rect, Scan};
use tools::latex::{LatexError, Model, Pix2Text};

use crate::app::{Document, State};
use crate::maths::Maths;

/// Pixels either way of the picture on the card: more than it shows, and fits any texture.
const PICTURE_SIDE: usize = 1024;

type Loaded = Result<Box<dyn Model>, LatexError>;
type Load = Arc<dyn Fn() -> Loaded + Send + Sync>;

/// The equation last asked for, and the thread that reads them.
pub struct Equations {
    /// The key for reading one was pressed in this frame, and nothing has answered it yet.
    pub asked: bool,
    pub shown: Option<Equation>,
    /// The one dismissed in the last frame. Its picture may have come in that very frame, too
    /// late for `SkoliaApp::hold_textures`, and been painted.
    pub dismissed: Option<Equation>,
    /// Draws what was read.
    pub maths: Maths,
    /// How the worker gets its model.
    pub load: Load,
    worker: Option<Sender<Job>>,
}

impl Default for Equations {
    fn default() -> Self {
        Self {
            asked: false,
            shown: None,
            dismissed: None,
            maths: Maths::default(),
            load: Arc::new(installed),
            worker: None,
        }
    }
}

/// The model that came with the program.
fn installed() -> Loaded {
    let runtime = crate::bundled("onnxruntime.dll", "onnxruntime/onnxruntime.dll");
    let folder = crate::bundled("models/pix2text-mfr-1.5", "models/pix2text-mfr-1.5");
    // Absolute, or Windows would look for the runtime in other folders too.
    let runtime = absolute(runtime).map_err(|e| LatexError::Unavailable(e.to_string()))?;
    Ok(Box::new(Pix2Text::load(&runtime, &folder)?))
}

/// An equation being read, or what came of it, until it is dismissed.
pub struct Equation {
    doc: DocHandle,
    pub progress: Arc<Progress>,
    updates: Receiver<Update>,
    /// What was in the box, and its size in points.
    pub picture: Option<(TextureHandle, Vec2)>,
    pub outcome: Outcome,
    /// Something else was copied since this was asked for.
    overtaken: bool,
}

pub enum Outcome {
    Reading,
    /// The LaTeX, and whether it is on the clipboard.
    Read {
        latex: String,
        copied: bool,
    },
    Failed(String),
}

impl Drop for Equation {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }
}

enum Job {
    /// Only have the model ready.
    Load,
    Read(Box<Read>),
}

struct Read {
    engine: EngineHandle,
    doc: DocHandle,
    page: u32,
    rect: Rect,
    turns: u8,
    progress: Arc<Progress>,
    updates: Sender<Update>,
}

enum Update {
    Picture(Scan),
    Done(Result<String, LatexError>),
}

impl Equations {
    /// Has the model loaded before there is an equation to read.
    pub fn get_ready(&mut self, ctx: &Context) {
        self.send(ctx, Job::Load);
    }

    /// Whether the worker took `job`; starts it if it is not running.
    fn send(&mut self, ctx: &Context, job: Job) -> bool {
        if self.worker.is_none() {
            let (jobs, job_rx) = mpsc::channel();
            let (load, ctx) = (self.load.clone(), ctx.clone());
            let thread = thread::Builder::new().name("equations".into());
            let started = thread.spawn(move || work(&job_rx, &*load, &ctx));
            self.worker = started.is_ok().then_some(jobs);
        }
        let sent = self.worker.as_ref().is_some_and(|w| w.send(job).is_ok());
        if !sent {
            // It has died: the next equation gets a new one.
            self.worker = None;
        }
        sent
    }
}

fn work(jobs: &Receiver<Job>, load: &dyn Fn() -> Loaded, ctx: &Context) {
    let mut model = None;
    for job in jobs {
        let read = match job {
            // Why it cannot be loaded is said when there is an equation to read.
            Job::Load => {
                let _ = guarded(&mut model, |model| ready(model, load).map(|_| ()));
                continue;
            }
            Job::Read(read) => read,
        };
        if read.progress.cancelled() {
            continue;
        }
        let tell = |update| {
            let _ = read.updates.send(update);
            ctx.request_repaint();
        };
        let scan = read
            .engine
            .scan_box(read.doc, read.page, read.rect, read.turns);
        let done = match scan {
            Err(e) => Err(LatexError::Failed(e.to_string())),
            Ok(scan) => {
                tell(Update::Picture(scan.clone()));
                guarded(&mut model, |model| {
                    ready(model, load)?.read(&scan, &read.progress)
                })
            }
        };
        tell(Update::Done(done));
    }
}

/// The model, loaded if it is not yet.
fn ready<'a>(
    model: &'a mut Option<Box<dyn Model>>,
    load: &dyn Fn() -> Loaded,
) -> Result<&'a mut Box<dyn Model>, LatexError> {
    if model.is_none() {
        *model = Some(load()?);
    }
    model
        .as_mut()
        .ok_or_else(|| LatexError::Failed("it is not loaded".into()))
}

/// Runs `f`, so that a bug in the runtime neither stops the worker nor leaves a broken model.
fn guarded<T>(
    model: &mut Option<Box<dyn Model>>,
    f: impl FnOnce(&mut Option<Box<dyn Model>>) -> Result<T, LatexError>,
) -> Result<T, LatexError> {
    catch_unwind(AssertUnwindSafe(|| f(model))).unwrap_or_else(|_| {
        *model = None;
        Err(LatexError::Failed("it stopped unexpectedly".into()))
    })
}

/// Reads what is in `rect` on a page of the document in hand, in place of any equation still
/// being read.
pub fn start(ctx: &Context, state: &mut State, page: u32, rect: Rect) {
    let Some(doc) = state.doc.handle() else {
        return;
    };
    let progress = Arc::new(Progress::default());
    let (updates, received) = mpsc::channel();
    let read = Read {
        engine: state.engine.clone(),
        doc,
        page,
        rect,
        turns: state.turns(page),
        progress: progress.clone(),
        updates,
    };
    let sent = state.equations.send(ctx, Job::Read(Box::new(read)));
    state.equations.shown = Some(Equation {
        doc,
        progress,
        updates: received,
        picture: None,
        outcome: if sent {
            Outcome::Reading
        } else {
            Outcome::Failed("the reader could not be started".into())
        },
        overtaken: false,
    });
    state.view.area = None;
    ctx.request_repaint();
}

/// Takes what the worker has sent, and puts the LaTeX on the clipboard. Call after everything
/// else that copies in a frame.
pub fn poll(ctx: &Context, state: &mut State) {
    let Some(equation) = &mut state.equations.shown else {
        return;
    };
    let beside = state.other.as_ref().and_then(|other| other.doc.as_ref());
    let mut open = [Some(&state.doc), beside].into_iter().flatten();
    if !open.any(|doc: &Document| doc.handle() == Some(equation.doc)) {
        let unread = matches!(equation.outcome, Outcome::Reading);
        state.equations.shown = None;
        if unread {
            let said = "The equation was not read: its document was closed.";
            state.place_keys.say(ctx, said.into());
        }
        return;
    }
    if !matches!(equation.outcome, Outcome::Reading) {
        return;
    }
    // What the reader has copied since is not to be lost to an equation that took its time.
    // shortcut: copying in another program is not noticed; ask Windows for the clipboard's
    // sequence number if that ever loses something.
    equation.overtaken |= ctx.output(|o| !o.copied_text.is_empty())
        || ctx.input(|i| {
            let mut events = i.events.iter();
            events.any(|e| matches!(e, Event::Copy | Event::Cut))
        });
    loop {
        match equation.updates.try_recv() {
            Ok(Update::Picture(scan)) => {
                let image = picture(&scan);
                let texture = ctx.load_texture("equation", image, TextureOptions::LINEAR);
                equation.picture = Some((texture, Vec2::from(scan.size)));
            }
            Ok(Update::Done(Ok(latex))) => {
                let copied = !equation.overtaken;
                if copied {
                    ctx.copy_text(latex.clone());
                }
                equation.outcome = Outcome::Read { latex, copied };
                return;
            }
            Ok(Update::Done(Err(why))) => {
                equation.outcome = Outcome::Failed(why.to_string());
                return;
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                equation.outcome = Outcome::Failed("the reading stopped unexpectedly".into());
                return;
            }
        }
    }
}

/// `scan` to be shown, shrunk by whole pixels if it is large.
fn picture(scan: &Scan) -> ColorImage {
    let step = scan.width.max(scan.height).div_ceil(PICTURE_SIDE).max(1);
    let (width, height) = (scan.width.div_ceil(step), scan.height.div_ceil(step));
    let mut grey = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let across = x * step..((x + 1) * step).min(scan.width);
            let down = y * step..((y + 1) * step).min(scan.height);
            let count = across.len() * down.len();
            let rows = down.map(|y| &scan.grey[y * scan.width..][across.clone()]);
            let sum: usize = rows.flatten().map(|&v| usize::from(v)).sum();
            grey.push((sum / count.max(1)) as u8);
        }
    }
    ColorImage::from_gray([width, height], &grey)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_picture_is_shrunk_to_fit_a_texture() {
        let scan = |width: usize, height: usize| Scan {
            width,
            height,
            // Black and white columns in turn.
            grey: (0..width * height)
                .map(|i| [0, 255][i % width % 2])
                .collect(),
            size: (1.0, 1.0),
        };
        let small = picture(&scan(5, 3));
        assert_eq!(small.size, [5, 3]);
        assert_eq!((small.pixels[0].r(), small.pixels[1].r()), (0, 255));
        let large = picture(&scan(2049, 10));
        assert_eq!(large.size, [683, 4]);
        assert!(large.pixels.iter().all(|p| (80..=175).contains(&p.r())));
    }
}
