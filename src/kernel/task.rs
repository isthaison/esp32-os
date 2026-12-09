//! Cooperative tasks.
//!
//! A task is a heap-boxed future plus the bookkeeping the scheduler needs. The
//! scheduler is cooperative: tasks yield at `.await` points, and are woken by
//! wakers (timers, shell input, other tasks).

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::task::Wake;
use core::future::Future;
use core::pin::Pin;
use core::sync::atomic::{AtomicBool, Ordering};
use core::task::{Context, Poll, Waker};
use portable_atomic::AtomicU64;

use super::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Ready,
    Running,
    Sleeping,
    Finished,
}

impl TaskState {
    pub const fn as_str(self) -> &'static str {
        match self {
            TaskState::Ready => "ready",
            TaskState::Running => "running",
            TaskState::Sleeping => "sleeping",
            TaskState::Finished => "finished",
        }
    }
}

type BoxFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

pub struct Task {
    pub id: u32,
    pub name: &'static str,
    pub polls: AtomicU64,
    ready: AtomicBool,
    running: AtomicBool,
    finished: AtomicBool,
    future: Mutex<Option<BoxFuture>>,
    waker: Mutex<Option<Waker>>,
}

struct TaskWaker {
    task: Arc<Task>,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.task.ready.store(true, Ordering::Release);
    }
}

impl Task {
    pub(super) fn new(id: u32, name: &'static str, future: BoxFuture) -> Arc<Self> {
        let task = Arc::new(Self {
            id,
            name,
            polls: AtomicU64::new(0),
            ready: AtomicBool::new(true),
            running: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            future: Mutex::new(Some(future)),
            waker: Mutex::new(None),
        });

        // The waker holds a strong reference to the task, exactly like
        // `alloc::task::Wake` expects.
        let waker = Waker::from(Arc::new(TaskWaker {
            task: Arc::clone(&task),
        }));
        task.waker.with(|slot| *slot = Some(waker));
        task
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire) && !self.is_finished()
    }

    pub fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Cancel the task: drop its future and mark it finished.
    pub fn abort(&self) {
        self.finished.store(true, Ordering::Release);
        self.ready.store(false, Ordering::Release);
        self.future.with(|slot| slot.take());
        self.waker.with(|slot| slot.take());
    }

    pub fn state(&self) -> TaskState {
        if self.is_finished() {
            TaskState::Finished
        } else if self.running.load(Ordering::Acquire) {
            TaskState::Running
        } else if self.ready.load(Ordering::Acquire) {
            TaskState::Ready
        } else {
            TaskState::Sleeping
        }
    }

    /// Poll the task once. Returns `true` when the future completed.
    pub fn poll(&self) -> bool {
        self.ready.store(false, Ordering::Release);
        self.running.store(true, Ordering::Release);
        self.polls.fetch_add(1, Ordering::Relaxed);

        // Take the future out of the slot so user code can allocate, spawn
        // tasks or print while it is being polled. The scheduler is
        // single-threaded, so nobody else can poll this task concurrently.
        let mut future = self.future.with(|slot| slot.take());

        let finished = match future.as_mut() {
            Some(future) => {
                let waker = self
                    .waker
                    .with(|slot| slot.clone())
                    .expect("task waker missing");

                let mut cx = Context::from_waker(&waker);
                matches!(future.as_mut().poll(&mut cx), Poll::Ready(()))
            }
            None => true,
        };

        self.running.store(false, Ordering::Release);

        if finished {
            // Dropping `future` here also breaks the task <-> waker cycle.
            self.finished.store(true, Ordering::Release);
        } else {
            self.future.with(|slot| *slot = future);
        }

        finished
    }
}
