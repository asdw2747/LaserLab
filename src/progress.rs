use anyhow::{Result, bail};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

/// Events emitted by a build for the desktop UI. The CLI reporter prints logs
/// directly and sends no events.
#[derive(Debug, Clone)]
pub enum BuildEvent {
    Log(String),
    Progress { fraction: f32, label: String },
}

#[derive(Clone, Default)]
pub struct Reporter {
    tx: Option<Sender<BuildEvent>>,
    cancel: Option<Arc<AtomicBool>>,
    quiet: bool,
}

impl Reporter {
    pub fn console() -> Self {
        Self::default()
    }

    pub fn quiet() -> Self {
        Self {
            tx: None,
            cancel: None,
            quiet: true,
        }
    }

    pub fn channel(tx: Sender<BuildEvent>, cancel: Arc<AtomicBool>) -> Self {
        Self {
            tx: Some(tx),
            cancel: Some(cancel),
            quiet: false,
        }
    }

    pub fn log(&self, message: impl Into<String>) {
        let message = message.into();
        if let Some(tx) = &self.tx {
            let _ = tx.send(BuildEvent::Log(message));
        } else if !self.quiet {
            println!("{message}");
        }
    }

    pub fn warn(&self, message: impl Into<String>) {
        let message = message.into();
        if let Some(tx) = &self.tx {
            let _ = tx.send(BuildEvent::Log(format!("warning: {message}")));
        } else if !self.quiet {
            eprintln!("{message}");
        }
    }

    pub fn progress(&self, fraction: f32, label: impl Into<String>) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(BuildEvent::Progress {
                fraction: fraction.clamp(0.0, 1.0),
                label: label.into(),
            });
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    pub fn check_cancel(&self) -> Result<()> {
        if self.cancelled() {
            bail!("build cancelled");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn channel_reports_logs_progress_and_cancel() {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let reporter = Reporter::channel(tx, Arc::clone(&cancel));
        reporter.log("hello");
        reporter.progress(0.5, "half");
        assert!(matches!(rx.recv().unwrap(), BuildEvent::Log(s) if s == "hello"));
        assert!(
            matches!(rx.recv().unwrap(), BuildEvent::Progress { fraction, .. } if (fraction - 0.5).abs() < 0.001)
        );
        reporter.check_cancel().unwrap();
        cancel.store(true, Ordering::Relaxed);
        assert!(reporter.cancelled());
        assert!(reporter.check_cancel().is_err());
    }
}
