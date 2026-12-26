use super::*;
use std::{sync::mpsc, time::Duration};

// The network call can be parked in the breaker. Poll from the coordinator
// without issuing any probe or manufacturing a second completion event.
fn observe(
    rx: mpsc::Receiver<TaskProgress>,
    mut wait: impl FnMut() -> u64,
    mut emit: impl FnMut(TaskProgress, bool),
    tick: Duration,
) {
    let mut last: Option<TaskProgress> = None;
    let mut previous = 0;
    loop {
        match rx.recv_timeout(tick) {
            Ok(p) => {
                last = Some(p.clone());
                previous = 0;
                emit(p, false);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let seconds = wait();
                if let Some(mut p) = last.clone().filter(|_| seconds != previous) {
                    previous = seconds;
                    if seconds > 0 {
                        p.stage = "cooldown";
                        p.recovery.wait_seconds = seconds;
                    }
                    p.batch_id = None;
                    emit(p, true);
                }
            }
        }
    }
}

impl Runner<'_> {
    pub(super) fn tracked(
        &self,
        store: &mut Store,
        sample: Option<usize>,
        report: &mut impl FnMut(TaskProgress),
    ) -> Result<HashMap<usize, String>, String> {
        let Some(client) = self.model.http() else {
            return self.execute(store, sample, report);
        };
        std::thread::scope(|scope| {
            let (tx, rx) = mpsc::channel();
            let (ack, confirmed) = mpsc::channel();
            let worker = scope.spawn(move || {
                self.execute(store, sample, &mut |p| {
                    if tx.send(p).is_ok() {
                        let _ = confirmed.recv();
                    }
                })
            });
            observe(
                rx,
                || client.circuit_wait(),
                |p, tick| {
                    report(p);
                    if !tick {
                        let _ = ack.send(());
                    }
                },
                Duration::from_millis(200),
            );
            worker
                .join()
                .map_err(|_| "翻译进度线程已中断。".to_owned())?
        })
    }
}

#[test]
fn countdown_reports_progress_even_during_a_blocking_request() {
    let (sender, receiver) = mpsc::channel();
    let mut p = TaskProgress::new(12, 300, "review");
    p.recovery.queued = 2;
    sender.send(p).unwrap();
    let mut got = Vec::new();
    let mut tx = Some(sender);
    observe(
        receiver,
        || {
            tx.take();
            21
        },
        |p, _| got.push(p),
        Duration::ZERO,
    );
    assert_eq!(got.len(), 2);
    assert_eq!(got[1].stage, "cooldown");
    assert_eq!(
        (
            got[1].done,
            got[1].recovery.queued,
            got[1].recovery.wait_seconds
        ),
        (12, 2, 21)
    );
}
