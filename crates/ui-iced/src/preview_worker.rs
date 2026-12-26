//! Generic latest-wins background worker (`L6`) for heavy CPU/ONNX edit previews.
//!
//! Coalesces rapid slider drags by overwriting any unstarted pending job, runs work off the
//! main UI thread, and invokes `wake_fn` upon completion so `iced` refreshes immediately.

use std::sync::{Arc, Condvar, Mutex};

struct WorkerState<J, R> {
    pending: Option<J>,
    completed: Option<R>,
    shutdown: bool,
}

/// Single-thread latest-wins background worker for non-blocking edit previews.
pub struct LatestWinsWorker<J, R> {
    shared: Arc<(Mutex<WorkerState<J, R>>, Condvar)>,
}

impl<J, R> LatestWinsWorker<J, R>
where
    J: Send + 'static,
    R: Send + 'static,
{
    pub fn new(wake_fn: Arc<dyn Fn() + Send + Sync>, run: impl Fn(J) -> R + Send + 'static) -> Self {
        let shared =
            Arc::new((Mutex::new(WorkerState { pending: None, completed: None, shutdown: false }), Condvar::new()));
        let worker_shared = Arc::clone(&shared);
        let _ = std::thread::Builder::new().name("preview-worker".into()).spawn(move || {
            let (lock, cvar) = &*worker_shared;
            loop {
                let job = {
                    let Ok(mut guard) = lock.lock() else {
                        break;
                    };
                    while guard.pending.is_none() && !guard.shutdown {
                        let Ok(next) = cvar.wait(guard) else {
                            return;
                        };
                        guard = next;
                    }
                    if guard.shutdown {
                        break;
                    }
                    guard.pending.take()
                };
                let Some(job) = job else {
                    continue;
                };
                let result = run(job);
                if let Ok(mut guard) = lock.lock() {
                    if guard.shutdown {
                        break;
                    }
                    guard.completed = Some(result);
                }
                wake_fn();
            }
        });
        Self { shared }
    }

    /// Replaces any unstarted pending job with `job` and wakes the worker thread.
    pub fn submit(&self, job: J) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.pending = Some(job);
            cvar.notify_one();
        }
    }

    /// Takes the most recently completed result, if any.
    pub fn take_completed(&self) -> Option<R> {
        let (lock, _) = &*self.shared;
        lock.lock().ok().and_then(|mut guard| guard.completed.take())
    }

    /// Drops any unstarted pending job and unread completed result.
    pub fn clear(&self) {
        let (lock, _) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.pending = None;
            guard.completed = None;
        }
    }
}

impl<J, R> Drop for LatestWinsWorker<J, R> {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.shutdown = true;
            guard.pending = None;
            cvar.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn worker_runs_job_and_invokes_wake_callback() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let w = Arc::clone(&wakes);
        let worker = LatestWinsWorker::new(
            Arc::new(move || {
                w.fetch_add(1, Ordering::SeqCst);
            }),
            |n: u32| n * 2,
        );

        worker.submit(21);
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut got = None;
        while Instant::now() < deadline {
            if let Some(v) = worker.take_completed() {
                got = Some(v);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(got, Some(42));
        assert!(wakes.load(Ordering::SeqCst) >= 1);
    }

    #[test]
    fn worker_coalesces_pending_jobs_to_latest() {
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let g = Arc::clone(&gate);
        let worker = LatestWinsWorker::new(Arc::new(|| {}), move |n: u32| {
            if n == 1 {
                let (lock, cvar) = &*g;
                if let Ok(mut ready) = lock.lock() {
                    while !*ready {
                        if let Ok(next) = cvar.wait(ready) {
                            ready = next;
                        } else {
                            break;
                        }
                    }
                }
            }
            n
        });

        worker.submit(1);
        std::thread::sleep(Duration::from_millis(15));
        worker.submit(2);
        worker.submit(3);
        worker.submit(99);

        let (lock, cvar) = &*gate;
        if let Ok(mut ready) = lock.lock() {
            *ready = true;
            cvar.notify_all();
        }

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut last = 0;
        while Instant::now() < deadline && last != 99 {
            if let Some(v) = worker.take_completed() {
                last = v;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(last, 99);
    }
}
