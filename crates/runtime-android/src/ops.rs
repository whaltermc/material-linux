//! Progress and cancellation state shared between JNI calls and the app.
//!
//! The app creates an operation id, passes it to a long blocking call (for
//! example `nativeInstall`), and polls `nativeOperationStatus` from another
//! thread. `nativeOperationCancel` requests a clean stop; the worker returns
//! `runtime_core::Error::Canceled` and cleans up its partial files.

use runtime_core::{Cancellation, Progress, ProgressEvent, Stage};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize)]
pub struct ProgressSnapshot {
    pub stage: String,
    pub done: u64,
    pub total: Option<u64>,
    pub message: String,
    pub fraction: Option<f32>,
    pub cancelled: bool,
}

impl Default for ProgressSnapshot {
    fn default() -> Self {
        Self {
            stage: "starting".to_string(),
            done: 0,
            total: None,
            message: "Starting".to_string(),
            fraction: None,
            cancelled: false,
        }
    }
}

#[derive(Default)]
pub struct OperationState {
    cancel: Cancellation,
    last: Mutex<Option<ProgressSnapshot>>,
}

impl OperationState {
    pub fn snapshot(&self) -> ProgressSnapshot {
        let mut snapshot = self.last.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
        snapshot.cancelled = self.cancel.is_cancelled();
        snapshot
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
        if let Some(snapshot) = self.last.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            snapshot.message = "Cancelling...".to_string();
        }
    }
}

impl Progress for OperationState {
    fn report(&self, event: ProgressEvent) {
        let snapshot = ProgressSnapshot {
            stage: stage_name(event.stage).to_string(),
            done: event.done,
            total: event.total,
            fraction: event.fraction(),
            message: event.message,
            cancelled: self.cancel.is_cancelled(),
        };
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(snapshot);
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

fn stage_name(stage: Stage) -> &'static str {
    match stage {
        Stage::Resolve => "resolve",
        Stage::Download => "download",
        Stage::Verify => "verify",
        Stage::Extract => "extract",
        Stage::Backup => "backup",
        Stage::Restore => "restore",
        Stage::Remove => "remove",
    }
}

fn registry() -> &'static Mutex<HashMap<u64, Arc<OperationState>>> {
    static REGISTRY: OnceLock<Mutex<HashMap<u64, Arc<OperationState>>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn create() -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, Arc::new(OperationState::default()));
    id
}

pub fn get(id: u64) -> Option<Arc<OperationState>> {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .cloned()
}

pub fn status(id: u64) -> Option<ProgressSnapshot> {
    get(id).map(|op| op.snapshot())
}

pub fn cancel(id: u64) -> bool {
    match get(id) {
        Some(op) => {
            op.cancel();
            true
        }
        None => false,
    }
}

pub fn release(id: u64) -> bool {
    registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id)
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_progress_and_cancels() {
        let id = create();
        let op = get(id).unwrap();
        assert_eq!(op.snapshot().stage, "starting");
        op.report(ProgressEvent::new(Stage::Download, 50, Some(100), "downloading"));
        let snap = status(id).unwrap();
        assert_eq!(snap.stage, "download");
        assert_eq!(snap.fraction, Some(0.5));
        assert!(!snap.cancelled);
        assert!(!op.is_cancelled());
        assert!(cancel(id));
        assert!(op.is_cancelled());
        assert!(status(id).unwrap().cancelled);
        assert!(release(id));
        assert!(status(id).is_none());
        assert!(!cancel(id));
    }
}
