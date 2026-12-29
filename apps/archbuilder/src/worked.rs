//! Figures of a window that are worked out on a thread of their own, again after every change of
//! the model.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use arc_doc::Snapshot;
use arc_ui::egui;

type Outcome<T> = (Snapshot, Option<T>);

/// The last figures and the ones being worked out.
pub struct Worked<T> {
    running: Option<(Snapshot, Receiver<Outcome<T>>)>,
    outcome: Option<Outcome<T>>,
}

impl<T: Send + 'static> Worked<T> {
    /// Nothing worked out yet.
    pub const fn new() -> Self {
        Self {
            running: None,
            outcome: None,
        }
    }

    /// Takes finished figures, starts `work` when the last are of another model, and gives the
    /// last ones: `None` before the first are done, `Some(None)` when the work broke off.
    pub fn follow(
        &mut self,
        snapshot: &Snapshot,
        ctx: &egui::Context,
        work: fn(&Snapshot) -> T,
    ) -> Option<Option<&T>> {
        if let Some((of, done)) = &self.running {
            match done.try_recv() {
                Ok(outcome) => self.outcome = Some(outcome),
                // The work broke off: say so, and do not start it again on the same model.
                Err(TryRecvError::Disconnected) => self.outcome = Some((of.clone(), None)),
                Err(TryRecvError::Empty) => return self.last(),
            }
            self.running = None;
        }
        if !self.outcome.as_ref().is_some_and(|o| o.0.ptr_eq(snapshot)) {
            let (send, done) = channel();
            let (of, ctx) = (snapshot.clone(), ctx.clone());
            self.running = Some((of.clone(), done));
            std::thread::spawn(move || {
                let figures = Some(work(&of));
                // The window may have been closed meanwhile.
                let _ = send.send((of, figures));
                ctx.request_repaint();
            });
        }
        self.last()
    }

    fn last(&self) -> Option<Option<&T>> {
        self.outcome.as_ref().map(|o| o.1.as_ref())
    }
}
