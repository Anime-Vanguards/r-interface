//! A frame's layer jobs rasterized while the GUI thread still draws the frame's nodes (scene_draw.rs
//! DrawPreparer::queue_raster), instead of all at once after the last node: the GUI thread then waits for what is left.
//! The results are the jobs' own, in whatever order they ran.
//!
//! A job may wait for a value that another job is making (a shadow's alpha, in a OnceLock) only while that one is made
//! without the pool: a thread that waits for rows runs other jobs meanwhile, and one of those could wait for the value
//! whose rows it is holding up, for ever.
use std::any::Any;
use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

type Job<R> = Box<dyn FnOnce() -> R + Send>;

struct State<R> {
    /// The jobs no thread has taken, the most expensive last (of two equal ones the one queued later first)
    waiting: BTreeMap<(u64, Reverse<usize>), Job<R>>,
    /// Each job's result once it ran (a panic's payload: it goes on where the result is taken)
    results: Vec<Option<Result<R, Box<dyn Any + Send>>>>,
    /// The job whose result the taking thread waits for
    awaited: Option<usize>,
}

struct Shared<R> {
    state: Mutex<State<R>>,
    arrived: Condvar,
}

impl<R> Shared<R> {
    fn lock(&self) -> MutexGuard<'_, State<R>> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn run(&self, index: usize, job: Job<R>) {
        let result = catch_unwind(AssertUnwindSafe(job));
        let mut state = self.lock();
        state.results[index] = Some(result);
        if state.awaited == Some(index) {
            self.arrived.notify_one();
        }
    }
}

/// Jobs started one by one ([`Self::start`]) on a pool's threads, each thread taking the most expensive one waiting
pub(super) struct RasterAhead<R> {
    shared: Arc<Shared<R>>,
    costs: Vec<u64>,
}

impl<R: Send + 'static> RasterAhead<R> {
    pub(super) fn new() -> Self {
        let state = State { waiting: BTreeMap::new(), results: Vec::new(), awaited: None };
        Self { shared: Arc::new(Shared { state: Mutex::new(state), arrived: Condvar::new() }), costs: Vec::new() }
    }

    /// Queues `job` for the pool; its index for [`Self::cancel`] and [`Self::take`]
    pub(super) fn start(&mut self, pool: &rayon::ThreadPool, cost: u64, job: Job<R>) -> usize {
        let index = self.costs.len();
        self.costs.push(cost);
        {
            let mut state = self.shared.lock();
            state.results.push(None);
            state.waiting.insert((cost, Reverse(index)), job);
        }
        let shared = self.shared.clone();
        pool.spawn(move || work(&shared));
        index
    }

    /// Drops a job no thread has taken yet (one that runs, or ran, leaves a result nobody takes)
    pub(super) fn cancel(&mut self, index: usize) {
        let key = (self.costs[index], Reverse(index));
        let job = self.shared.lock().waiting.remove(&key);
        drop(job);
    }

    /// The job's result. Until it is there this thread runs the cheapest waiting jobs itself, those below `own_cost`
    /// (a larger one splits its rows, which belongs on the pool).
    pub(super) fn take(&mut self, index: usize, own_cost: u64) -> R {
        let mut state = self.shared.lock();
        loop {
            if let Some(result) = state.results[index].take() {
                drop(state);
                return result.unwrap_or_else(|panic| resume_unwind(panic));
            }
            if state.waiting.first_key_value().is_some_and(|((cost, _), _)| *cost < own_cost)
                && let Some(((_, Reverse(own)), job)) = state.waiting.pop_first()
            {
                drop(state);
                self.shared.run(own, job);
                state = self.shared.lock();
                continue;
            }
            state.awaited = Some(index);
            state = self.shared.arrived.wait(state).unwrap_or_else(|error| error.into_inner());
            state.awaited = None;
        }
    }
}

/// Jobs left waiting are never run: a frame that failed takes none of its layers
impl<R> Drop for RasterAhead<R> {
    fn drop(&mut self) {
        let waiting = std::mem::take(&mut self.shared.lock().waiting);
        drop(waiting);
    }
}

/// Runs these waiting jobs until none is left. Nothing when this thread is inside one of them already (a job that splits
/// its rows runs other work of the pool while it waits for them): another here would hold that one up, and this thread
/// takes what still waits when it is done. Inside another list's job (a failed frame's last) they run: that thread does
/// not come back to this list.
fn work<R>(shared: &Shared<R>) {
    thread_local! { static INSIDE: Cell<usize> = const { Cell::new(0) }; }
    let list = std::ptr::from_ref(shared) as usize;
    let outer = INSIDE.replace(list);
    if outer != list {
        loop {
            let next = shared.lock().waiting.pop_last();
            let Some(((_, Reverse(index)), job)) = next else { break };
            shared.run(index, job);
        }
    }
    INSIDE.set(outer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rayon::prelude::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn pool(threads: usize) -> rayon::ThreadPool {
        rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap()
    }

    /// Every job runs once and gives its own result, whatever thread ran it, also when jobs split their own work on the
    /// same pool and share a value that one of them makes (without the pool, the module's rule)
    #[test]
    fn every_job_gives_its_own_result_once() {
        fn sum(n: u64) -> u64 {
            (0..n * 50).into_par_iter().map(|i| i % 7).sum()
        }
        for threads in [1, 2, 8] {
            let pool = pool(threads);
            for own_cost in [0, 100, u64::MAX] {
                let runs = Arc::new(AtomicUsize::new(0));
                let slot = Arc::new(std::sync::OnceLock::<u64>::new());
                let mut ahead = RasterAhead::new();
                for n in 0..200u64 {
                    let (runs, slot) = (runs.clone(), slot.clone());
                    let job = move || {
                        runs.fetch_add(1, Ordering::Relaxed);
                        sum(n) + slot.get_or_init(|| (0..100_000).map(|i| i % 7).sum())
                    };
                    assert_eq!(ahead.start(&pool, n * 37 % 400, Box::new(job)) as u64, n);
                }
                let shared: u64 = (0..100_000).map(|i| i % 7).sum();
                for n in 0..200u64 {
                    assert_eq!(ahead.take(n as usize, own_cost), sum(n) + shared, "{threads} threads, job {n}");
                }
                assert_eq!(runs.load(Ordering::Relaxed), 200);
            }
        }
    }

    /// A pool of one thread held inside a job until `gate` is sent to
    fn held<R: Send + 'static>(ahead: &mut RasterAhead<R>, pool: &rayon::ThreadPool, result: R) -> (usize, std::sync::mpsc::Sender<()>) {
        let (gate, open) = std::sync::mpsc::channel::<()>();
        let (entered, inside) = std::sync::mpsc::channel::<()>();
        let job = move || {
            entered.send(()).unwrap();
            open.recv().unwrap();
            result
        };
        let index = ahead.start(pool, 1, Box::new(job));
        inside.recv().unwrap();
        (index, gate)
    }

    /// The most expensive waiting job is taken first; a cancelled one and those left when the list goes never run
    #[test]
    fn the_largest_first_and_the_cancelled_never() {
        let pool = pool(1);
        let order = Arc::new(Mutex::new(Vec::new()));
        let mut ahead = RasterAhead::new();
        let (first, gate) = held(&mut ahead, &pool, 0u64);
        let mut start = |cost: u64| {
            let order = order.clone();
            let job = move || {
                order.lock().unwrap().push(cost);
                cost
            };
            ahead.start(&pool, cost, Box::new(job))
        };
        let indices = [5, 900, 50, 800, 7].map(&mut start);
        ahead.cancel(indices[2]);
        gate.send(()).unwrap();
        assert_eq!(ahead.take(first, 0), 0);
        assert_eq!([0, 1, 3, 4].map(|i| ahead.take(indices[i], 0)), [5, 900, 800, 7]);
        assert_eq!(*order.lock().unwrap(), [900, 800, 7, 5]);

        let ran = Arc::new(AtomicUsize::new(0));
        let mut ahead = RasterAhead::new();
        let (_, gate) = held(&mut ahead, &pool, ());
        for _ in 0..10 {
            let ran = ran.clone();
            ahead.start(&pool, 1, Box::new(move || _ = ran.fetch_add(1, Ordering::Relaxed)));
        }
        drop(ahead);
        gate.send(()).unwrap();
        pool.install(|| ());
        assert_eq!(ran.load(Ordering::Relaxed), 0);
    }

    /// A list's jobs run when the pool's only thread meets them inside a job of an earlier list
    #[test]
    fn jobs_met_inside_another_lists_job_run() {
        let pool = Arc::new(pool(1));
        let (mut before, mut ahead) = (RasterAhead::new(), RasterAhead::new());
        let (gate, open) = std::sync::mpsc::channel::<()>();
        let (entered, inside) = std::sync::mpsc::channel::<()>();
        let job = move || {
            entered.send(()).unwrap();
            open.recv().unwrap();
            // (yields to the pool's other work, as waiting for split rows does)
            while rayon::yield_now() == Some(rayon::Yield::Executed) {}
        };
        let first = before.start(&pool, 1, Box::new(job));
        inside.recv().unwrap();
        let next = ahead.start(&pool, 1, Box::new(|| 7));
        gate.send(()).unwrap();
        before.take(first, 0);
        assert_eq!(ahead.take(next, 0), 7);
    }

    /// A job's panic goes on in the thread that takes its result, and the other jobs' results stay
    #[test]
    fn a_panic_reaches_the_thread_that_takes_the_result() {
        let pool = pool(2);
        let mut ahead = RasterAhead::new();
        let bad = ahead.start(&pool, 9, Box::new(|| -> u32 { panic!("a job's own") }));
        let good = ahead.start(&pool, 1, Box::new(|| 4));
        assert!(catch_unwind(AssertUnwindSafe(|| ahead.take(bad, 0))).is_err());
        assert_eq!(ahead.take(good, 0), 4);
    }
}
