//! Asynchronous multi-page dimension prober & bounded page decoder (`L1`, zero GUI).
//!
//! Used by Dual View (Manga) and Infinite Scroll (Manhwa) to keep scrolling at 60 fps
//! with flat VRAM/RAM usage and zero main-thread blocking.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

use crate::probe::{decode_page_rgba8, probe_fast_dimensions};

/// Completed decoded page ready for GPU texture upload in `L6`.
#[derive(Clone, Debug)]
pub struct DecodedPageEvent {
    pub epoch: u64,
    pub path: PathBuf,
    pub target_edge: u32,
    pub orig_width: u32,
    pub orig_height: u32,
    pub width: u32,
    pub height: u32,
    pub rgba8: Arc<Vec<u8>>,
}

/// Completed header-only dimension probe for fast spread/webtoon pre-layout.
#[derive(Clone, Debug)]
pub struct ProbedDimEvent {
    pub epoch: u64,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PageJob {
    epoch: u64,
    path: PathBuf,
    target_edge: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ProbeJob {
    epoch: u64,
    path: PathBuf,
}

struct SharedState {
    epoch: u64,
    shutdown: bool,
    probe_queue: VecDeque<ProbeJob>,
    probe_queued: HashSet<ProbeJob>,
    probe_in_flight: HashSet<ProbeJob>,
    failed_probes: HashSet<(u64, PathBuf)>,
    page_queue: VecDeque<PageJob>,
    page_queued: HashSet<PageJob>,
    page_in_flight: HashSet<PageJob>,
    failed_pages: HashSet<(u64, PathBuf)>,
    completed_dims: Vec<ProbedDimEvent>,
    completed_pages: Vec<DecodedPageEvent>,
}

/// Background coordinator for fast header probing + bounded concurrent page decoding.
pub struct PageDecodeCoordinator {
    shared: Arc<(Mutex<SharedState>, Condvar)>,
}

impl PageDecodeCoordinator {
    pub fn new(wake_fn: Arc<dyn Fn() + Send + Sync>) -> Self {
        let shared = Arc::new((
            Mutex::new(SharedState {
                epoch: 0,
                shutdown: false,
                probe_queue: VecDeque::new(),
                probe_queued: HashSet::new(),
                probe_in_flight: HashSet::new(),
                failed_probes: HashSet::new(),
                page_queue: VecDeque::new(),
                page_queued: HashSet::new(),
                page_in_flight: HashSet::new(),
                failed_pages: HashSet::new(),
                completed_dims: Vec::new(),
                completed_pages: Vec::new(),
            }),
            Condvar::new(),
        ));

        // Cap concurrency to 2 workers so heavy AVIF/HEIC decodes never starve the UI thread.
        for worker_idx in 0..2 {
            let s = Arc::clone(&shared);
            let wake = Arc::clone(&wake_fn);
            let _ = std::thread::Builder::new()
                .name(format!("page-decode-{worker_idx}"))
                .spawn(move || worker_loop(s, wake));
        }

        Self { shared }
    }

    pub fn reset_epoch(&self, epoch: u64) {
        let (lock, _) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.epoch = epoch;
            st.probe_queue.clear();
            st.probe_queued.clear();
            st.probe_in_flight.clear();
            st.failed_probes.clear();
            st.page_queue.clear();
            st.page_queued.clear();
            st.page_in_flight.clear();
            st.failed_pages.clear();
            st.completed_dims.clear();
            st.completed_pages.clear();
        }
    }

    /// Enqueues header-only dimension probes for `paths`.
    pub fn request_dimensions(&self, epoch: u64, paths: &[PathBuf]) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            if st.epoch != epoch {
                return;
            }
            let mut added = false;
            for path in paths {
                if st.failed_probes.contains(&(epoch, path.clone())) {
                    continue;
                }
                let job = ProbeJob { epoch, path: path.clone() };
                if !st.probe_in_flight.contains(&job) && st.probe_queued.insert(job.clone()) {
                    st.probe_queue.push_back(job);
                    added = true;
                }
            }
            if added {
                cvar.notify_all();
            }
        }
    }

    /// Enqueues priority page decodes for visible/prefetched pages at `target_edge`.
    pub fn request_pages(&self, epoch: u64, target_edge: u32, paths: &[PathBuf]) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            if st.epoch != epoch {
                return;
            }
            let cap = target_edge.clamp(256, 4096);
            // Keep pending queue focused on the latest visible window without duplicating in-flight jobs.
            st.page_queue.clear();
            st.page_queued.clear();
            for path in paths {
                if st.failed_pages.contains(&(epoch, path.clone())) {
                    continue;
                }
                let job = PageJob { epoch, path: path.clone(), target_edge: cap };
                if !st.page_in_flight.contains(&job) && st.page_queued.insert(job.clone()) {
                    st.page_queue.push_back(job);
                }
            }
            if !st.page_queue.is_empty() {
                cvar.notify_all();
            }
        }
    }

    pub fn poll_dimensions(&self) -> Vec<ProbedDimEvent> {
        let (lock, _) = &*self.shared;
        lock.lock().map_or_else(|_| Vec::new(), |mut st| std::mem::take(&mut st.completed_dims))
    }

    pub fn poll_pages(&self) -> Vec<DecodedPageEvent> {
        let (lock, _) = &*self.shared;
        lock.lock().map_or_else(|_| Vec::new(), |mut st| std::mem::take(&mut st.completed_pages))
    }
}

impl Drop for PageDecodeCoordinator {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.shared;
        if let Ok(mut st) = lock.lock() {
            st.shutdown = true;
            cvar.notify_all();
        }
    }
}

enum NextWork {
    Probe(ProbeJob),
    Page(PageJob),
}

fn worker_loop(shared: Arc<(Mutex<SharedState>, Condvar)>, wake: Arc<dyn Fn() + Send + Sync>) {
    let (lock, cvar) = &*shared;
    loop {
        let work = {
            let Ok(mut st) = lock.lock() else {
                break;
            };
            while st.probe_queue.is_empty() && st.page_queue.is_empty() && !st.shutdown {
                let Ok(next) = cvar.wait(st) else {
                    return;
                };
                st = next;
            }
            if st.shutdown {
                break;
            }
            // Prioritize visible page decodes ahead of background header probes so Dual/Manhwa pages appear immediately.
            if let Some(pg) = st.page_queue.pop_front() {
                st.page_queued.remove(&pg);
                st.page_in_flight.insert(pg.clone());
                Some(NextWork::Page(pg))
            } else if let Some(p) = st.probe_queue.pop_front() {
                st.probe_queued.remove(&p);
                st.probe_in_flight.insert(p.clone());
                Some(NextWork::Probe(p))
            } else {
                None
            }
        };

        let Some(work) = work else {
            continue;
        };

        match work {
            NextWork::Probe(job) => {
                let probed = probe_fast_dimensions(&job.path);
                let should_wake = if let Ok(mut st) = lock.lock() {
                    st.probe_in_flight.remove(&job);
                    if st.shutdown || st.epoch != job.epoch {
                        false
                    } else {
                        match probed {
                            Ok((w, h)) => {
                                st.completed_dims.push(ProbedDimEvent {
                                    epoch: job.epoch,
                                    path: job.path,
                                    width: w,
                                    height: h,
                                });
                                // Coalesce UI wakeups so probing a large folder does not spam redraws.
                                st.probe_queue.is_empty() || st.completed_dims.len().is_multiple_of(8)
                            }
                            Err(_) => {
                                st.failed_probes.insert((job.epoch, job.path));
                                false
                            }
                        }
                    }
                } else {
                    false
                };
                if should_wake {
                    wake();
                }
            }
            NextWork::Page(job) => {
                let decoded = decode_page_rgba8(&job.path, job.target_edge);
                let should_wake = if let Ok(mut st) = lock.lock() {
                    st.page_in_flight.remove(&job);
                    if st.shutdown || st.epoch != job.epoch {
                        false
                    } else {
                        match decoded {
                            Ok((ow, oh, dw, dh, rgba)) => {
                                st.completed_pages.push(DecodedPageEvent {
                                    epoch: job.epoch,
                                    path: job.path,
                                    target_edge: job.target_edge,
                                    orig_width: ow,
                                    orig_height: oh,
                                    width: dw,
                                    height: dh,
                                    rgba8: Arc::new(rgba),
                                });
                                true
                            }
                            Err(_) => {
                                st.failed_pages.insert((job.epoch, job.path));
                                false
                            }
                        }
                    }
                } else {
                    false
                };
                if should_wake {
                    wake();
                }
            }
        }
    }
}
