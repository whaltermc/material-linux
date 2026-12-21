/// Steps that report progress to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Resolve,
    Download,
    Verify,
    Extract,
    Backup,
    Restore,
    Remove,
}

/// One progress update. `total` is unknown for some steps.
#[derive(Debug, Clone)]
pub struct ProgressEvent {
    pub stage: Stage,
    pub done: u64,
    pub total: Option<u64>,
    pub message: String,
}

impl ProgressEvent {
    pub fn new(stage: Stage, done: u64, total: Option<u64>, message: impl Into<String>) -> Self {
        Self {
            stage,
            done,
            total,
            message: message.into(),
        }
    }

    /// Completion between 0.0 and 1.0, when the total is known.
    pub fn fraction(&self) -> Option<f32> {
        match self.total {
            Some(total) if total > 0 => Some((self.done as f32 / total as f32).clamp(0.0, 1.0)),
            _ => None,
        }
    }
}

/// Receives progress updates. Implementations must be cheap and must not
/// block for long: they are called from the worker thread.
pub trait Progress: Send + Sync {
    fn report(&self, event: ProgressEvent);
}

/// Discards all updates.
pub struct NoProgress;

impl Progress for NoProgress {
    fn report(&self, _event: ProgressEvent) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fraction_is_bounded() {
        assert_eq!(ProgressEvent::new(Stage::Download, 50, Some(100), "").fraction(), Some(0.5));
        assert_eq!(ProgressEvent::new(Stage::Download, 200, Some(100), "").fraction(), Some(1.0));
        assert_eq!(ProgressEvent::new(Stage::Download, 5, None, "").fraction(), None);
        assert_eq!(ProgressEvent::new(Stage::Download, 5, Some(0), "").fraction(), None);
    }
}
