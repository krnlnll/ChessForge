//! The Engine Lab's job queue: long measurements (SPRT, leagues, auto-tune, test
//! suites...) run one at a time on a background thread, report their progress and
//! partial result, can be cancelled, and land in the Lab history when they finish.
//! The queue lives as long as the app; the UI polls it.
use crate::app::{lock, Inner};
use serde::Serialize;
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use tauri::Emitter;

/// Most jobs kept in the list (finished ones beyond this are dropped, oldest first).
const KEEP: usize = 40;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobView {
    pub id: u64,
    pub kind: String,
    pub title: String,
    pub state: JobState,
    /// 0..1
    pub progress: f32,
    /// Unix seconds.
    pub queued: i64,
    pub finished: Option<i64>,
    /// The latest (partial while running) result.
    pub result: Value,
    pub error: Option<String>,
    /// The history row the finished result was saved as.
    pub run_id: Option<i64>,
}

struct Entry {
    view: JobView,
    cancel: Arc<AtomicBool>,
}

type Work = Box<dyn FnOnce(&Ctx) -> Result<Value, String> + Send>;

fn table() -> &'static Mutex<Vec<Entry>> {
    static T: OnceLock<Mutex<Vec<Entry>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(Vec::new()))
}

/// What a running job can do: report progress and see a cancel request.
pub struct Ctx {
    pub id: u64,
    cancel: Arc<AtomicBool>,
}

impl Ctx {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// A flag that turns true on cancel (for searches that take a stop signal).
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub fn progress(&self, p: f32, partial: Value) {
        let mut t = lock(table());
        if let Some(e) = t.iter_mut().find(|e| e.view.id == self.id) {
            e.view.progress = p.clamp(0.0, 1.0);
            e.view.result = partial;
        }
    }
}

/// A context for running job code directly (tests, and quick runs outside the queue).
pub fn detached() -> Ctx {
    Ctx { id: 0, cancel: Arc::new(AtomicBool::new(false)) }
}

/// The window to tell when a job ends ("lab-job" event), so the app can say so
/// even when the Lab is closed.
fn app_slot() -> &'static OnceLock<tauri::AppHandle> {
    static A: OnceLock<tauri::AppHandle> = OnceLock::new();
    &A
}

fn sender(inner: &Arc<Inner>) -> Sender<(u64, Work)> {
    static S: OnceLock<Mutex<Sender<(u64, Work)>>> = OnceLock::new();
    lock(S.get_or_init(|| {
        let (tx, rx) = channel::<(u64, Work)>();
        let inner = inner.clone();
        std::thread::Builder::new()
            .name("lab-jobs".into())
            .spawn(move || {
                // Blocks on the channel: no polling while the queue is empty.
                for (id, work) in rx {
                    run_one(&inner, id, work);
                }
            })
            .expect("lab job thread");
        Mutex::new(tx)
    }))
    .clone()
}

fn run_one(inner: &Arc<Inner>, id: u64, work: Work) {
    let cancel = {
        let mut t = lock(table());
        let Some(e) = t.iter_mut().find(|e| e.view.id == id) else { return };
        if e.cancel.load(Ordering::Relaxed) {
            e.view.state = JobState::Cancelled;
            e.view.finished = Some(crate::data::now());
            return;
        }
        e.view.state = JobState::Running;
        e.cancel.clone()
    };
    let ctx = Ctx { id, cancel: cancel.clone() };
    // A panic inside a job must not take the queue thread down.
    let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ctx))).unwrap_or_else(|_| Err("the job stopped with an internal error".into()));
    let mut t = lock(table());
    let Some(e) = t.iter_mut().find(|e| e.view.id == id) else { return };
    e.view.finished = Some(crate::data::now());
    match out {
        Ok(v) => {
            e.view.state = if cancel.load(Ordering::Relaxed) { JobState::Cancelled } else { JobState::Done };
            e.view.progress = 1.0;
            // Finished and cancelled runs both keep what they measured.
            let title = if e.view.state == JobState::Cancelled { format!("{} (stopped)", e.view.title) } else { e.view.title.clone() };
            e.view.run_id = lock(&inner.db).lab_run_add(&e.view.kind, &title, &v.to_string()).ok();
            e.view.result = v;
        }
        Err(err) => {
            e.view.state = JobState::Failed;
            e.view.error = Some(err);
        }
    }
    let done = JobView { result: Value::Null, ..e.view.clone() };
    drop(t);
    if let Some(app) = app_slot().get() {
        let _ = app.emit("lab-job", done);
    }
}

/// Queue a job; returns its id.
pub fn submit(inner: &Arc<Inner>, app: &tauri::AppHandle, kind: &str, title: &str, work: impl FnOnce(&Ctx) -> Result<Value, String> + Send + 'static) -> Result<u64, String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let _ = app_slot().set(app.clone());
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    {
        let mut t = lock(table());
        let active = t.iter().filter(|e| matches!(e.view.state, JobState::Queued | JobState::Running)).count();
        if active >= 12 {
            return Err("the Lab queue is full (12 jobs): wait for some to finish or cancel them".into());
        }
        t.push(Entry {
            view: JobView { id, kind: kind.into(), title: title.into(), state: JobState::Queued, progress: 0.0, queued: crate::data::now(), finished: None, result: Value::Null, error: None, run_id: None },
            cancel: Arc::new(AtomicBool::new(false)),
        });
        while t.len() > KEEP {
            let Some(i) = t.iter().position(|e| !matches!(e.view.state, JobState::Queued | JobState::Running)) else { break };
            t.remove(i);
        }
    }
    sender(inner).send((id, Box::new(work))).map_err(|_| "the Lab queue stopped".to_string())?;
    Ok(id)
}

pub fn list() -> Vec<JobView> {
    lock(table()).iter().map(|e| e.view.clone()).collect()
}

/// Ask a job to stop (a queued one never starts; a running one stops at its next check).
pub fn cancel(id: u64) -> bool {
    let t = lock(table());
    match t.iter().find(|e| e.view.id == id) {
        Some(e) => {
            e.cancel.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

/// Remove finished, failed and cancelled jobs from the list (their history stays).
pub fn clear_finished() {
    lock(table()).retain(|e| matches!(e.view.state, JobState::Queued | JobState::Running));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctx_reports_progress_and_cancel() {
        let ctx = detached();
        assert!(!ctx.cancelled());
        ctx.stop_flag().store(true, Ordering::Relaxed);
        assert!(ctx.cancelled());
        // A context that is not in the table: progress is a no-op.
        ctx.progress(0.5, Value::Null);
    }
}
