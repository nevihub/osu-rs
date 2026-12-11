//! Slider body meshes made ahead of time. A map's sliders are tessellated on worker threads while the play is made
//! ready, and the main thread adds them to the renderer a few at a time, so the frame that first draws a slider neither
//! tessellates nor uploads it (that was a 1.6 - 2.9 ms spike per slider, the first time it is drawn).

use osu_render::{tessellate_slider, Renderer, SliderId, SliderMesh};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Meshes per message from a worker.
const BATCH: usize = 16;
/// Finished batches allowed to wait for the main thread: the workers tessellate far faster than the main thread
/// adds meshes in its time slices, so an unbounded queue held every remaining mesh of the map in memory at once;
/// bounded, a worker waits with its next batch instead (its tessellation is the expensive part either way).
const QUEUED_BATCHES: usize = 4;
/// Bytes of mesh data the renderer holds per path point (vertices, indices and tables), rounded up from the layout of
/// `osu-render`'s `build_mesh`: a quad and a joint per point.
const BYTES_PER_POINT: usize = 260;
/// Bytes the GPU holds per path point at most (`build_mesh`: a disc and a quad, 4 vertices of 28 bytes and 12 indices
/// each), and per slider on top (two cap discs and their repeat).
const GPU_VERTEX_PER_POINT: usize = 224;
const GPU_INDEX_PER_POINT: usize = 48;
const GPU_VERTEX_PER_SLIDER: usize = 224;
const GPU_INDEX_PER_SLIDER: usize = 96;
/// The most the main thread spends adding meshes in one call. Adding is a copy into the arena (the GPU copy is written
/// by the frame's own upload), so a call is about this long or less.
const SLICE: Duration = Duration::from_micros(300);

/// One slider to tessellate: the renderer's id for its mesh and its path (playfield pixels).
pub type Job = (SliderId, Vec<[f32; 2]>);

/// A set of workers tessellating, and what has come back.
pub struct Prewarm {
    /// The ids of the jobs are `osu_lazer::playfield::slider_mesh_id`s: the layout of the window is mixed in when the meshes are added
    /// (the same way lazer's playfield draws them), so no job needs to know the window.
    lazer: bool,
    rx: Receiver<Vec<(SliderId, SliderMesh)>>,
    total: usize,
    added: usize,
    /// The budget the renderer needs for these meshes, in MiB (set on the first poll).
    budget_mib: u32,
    budget_set: bool,
    /// Upper bound of the GPU vertex and index bytes of all the meshes, to size the buffers once.
    gpu_bytes: (u64, u64),
    started: Instant,
    /// Time the main thread spent adding meshes.
    add_time: Duration,
    reported: bool,
}

/// MiB of mesh budget for `jobs`: the meshes with half as much again (a little room over the estimate), never below the renderer's default of 64.
pub fn budget_mib(jobs: &[Job]) -> u32 {
    let bytes: usize = jobs.iter().map(|(_, p)| p.len() * BYTES_PER_POINT + 512).sum();
    ((bytes + bytes / 2) >> 20).clamp(63, 4095) as u32 + 1
}

impl Prewarm {
    /// Starts tessellating `jobs` (in time order, so the first sliders of the map come first).
    pub fn start(jobs: Vec<Job>) -> Self {
        Self::start_with(jobs, false)
    }

    /// As [`Prewarm::start`] for the sliders of lazer's playfield: `jobs` come from `osu_lazer::playfield::slider_mesh_jobs`.
    pub fn start_lazer(jobs: Vec<osu_lazer::playfield::MeshJob>) -> Self {
        Self::start_with(jobs.into_iter().map(|(id, pts)| (SliderId(id), pts)).collect(), true)
    }

    fn start_with(jobs: Vec<Job>, lazer: bool) -> Self {
        let total = jobs.len();
        let budget_mib = budget_mib(&jobs);
        let gpu_bytes = jobs.iter().fold((0u64, 0u64), |(v, i), (_, p)| {
            ((v + (p.len() * GPU_VERTEX_PER_POINT + GPU_VERTEX_PER_SLIDER) as u64), (i + (p.len() * GPU_INDEX_PER_POINT + GPU_INDEX_PER_SLIDER) as u64))
        });
        let (tx, rx) = sync_channel(QUEUED_BATCHES);
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(1)).clamp(1, 4);
        // Round-robin, so every worker's first meshes are the earliest sliders.
        let mut lanes: Vec<Vec<Job>> = (0..workers).map(|_| Vec::new()).collect();
        for (i, j) in jobs.into_iter().enumerate() {
            lanes[i % workers].push(j);
        }
        for (k, lane) in lanes.into_iter().enumerate() {
            if lane.is_empty() {
                continue;
            }
            let tx = tx.clone();
            let spawned = std::thread::Builder::new().name(format!("osu-rs slider meshes {k}")).spawn(move || {
                let mut batch = Vec::with_capacity(BATCH);
                for (id, pts) in lane {
                    batch.push((id, tessellate_slider(&pts)));
                    if batch.len() == BATCH && tx.send(std::mem::replace(&mut batch, Vec::with_capacity(BATCH))).is_err() {
                        // The play is gone: nobody wants the rest.
                        return;
                    }
                }
                if !batch.is_empty() {
                    let _ = tx.send(batch);
                }
            });
            if let Err(e) = spawned {
                crate::diag_warn!("slider meshes: cannot start a worker ({e}); its sliders are made when they are first drawn");
            }
        }
        Prewarm { lazer, rx, total, added: 0, budget_mib, budget_set: false, gpu_bytes, started: Instant::now(), add_time: Duration::ZERO, reported: false }
    }

    /// Adds finished meshes to `r` for at most a couple of milliseconds. Returns true when every mesh is in.
    pub fn poll(&mut self, r: &mut Renderer) -> bool {
        if !self.budget_set {
            // A new map (new slider ids): the meshes of the map before are never drawn again. A restart of the same map
            // makes no new `Prewarm`, so it keeps its meshes.
            r.clear_slider_meshes();
            r.reserve_slider_meshes(self.gpu_bytes.0, self.gpu_bytes.1);
            r.set_mesh_budget_mib(self.budget_mib);
            self.budget_set = true;
        }
        let began = Instant::now();
        loop {
            match self.rx.try_recv() {
                Ok(batch) => {
                    self.added += if self.lazer {
                        let layout = r.layout();
                        r.add_slider_meshes(batch.into_iter().map(|(id, m)| (SliderId(osu_lazer::playfield::renderer_mesh_id(id.0, &layout)), m)))
                    } else {
                        r.add_slider_meshes(batch)
                    };
                    if began.elapsed() >= SLICE {
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.add_time += began.elapsed();
                    self.report();
                    return true;
                }
            }
        }
        self.add_time += began.elapsed();
        false
    }

    /// Like [`poll`](Self::poll), for the window's [`Renderer`]: only uploads when a
    /// finished mesh batch has actually arrived (or on the first call to set the budget).
    pub fn poll_host(&mut self, host: &mut Renderer) -> bool {
        if !self.budget_set {
            host.clear_slider_meshes();
            host.reserve_slider_meshes(self.gpu_bytes.0, self.gpu_bytes.1);
            host.set_mesh_budget_mib(self.budget_mib);
            self.budget_set = true;
        }
        let began = Instant::now();
        loop {
            match self.rx.try_recv() {
                Ok(batch) => {
                    self.added += {
                        if self.lazer {
                            let layout = host.layout();
                            host.add_slider_meshes(batch.into_iter().map(|(id, m)| (SliderId(osu_lazer::playfield::renderer_mesh_id(id.0, &layout)), m)))
                        } else {
                            host.add_slider_meshes(batch)
                        }
                    };
                    if began.elapsed() >= SLICE {
                        break;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.add_time += began.elapsed();
                    self.report();
                    return true;
                }
            }
        }
        self.add_time += began.elapsed();
        false
    }

    fn report(&mut self) {
        if !self.reported {
            self.reported = true;
            if self.total == 0 {
                return;
            }
            crate::say!(
                "sliders: {} of {} meshes prewarmed in {:.1} ms (main thread added them in {:.1} ms; mesh budget {} MiB)",
                self.added,
                self.total,
                self.started.elapsed().as_secs_f64() * 1000.0,
                self.add_time.as_secs_f64() * 1000.0,
                self.budget_mib
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_covers_the_meshes_and_never_goes_below_the_default() {
        assert_eq!(budget_mib(&[]), 64);
        let big: Vec<Job> = (0..2000).map(|i| (SliderId(i), vec![[0.0, 0.0]; 400])).collect();
        // 2000 sliders of 400 points: about 200 MiB of meshes.
        let mib = budget_mib(&big);
        assert!((200..=400).contains(&mib), "{mib}");
    }
}
