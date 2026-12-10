//! The cooperative scheduler / executor.
//!
//! The run loop is `while { poll ready tasks; if none, go to sleep }`. Tasks
//! become ready when their waker is invoked (timer interrupt, other task...).

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::future::Future;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use portable_atomic::AtomicU64;

use super::sync::Mutex;
use super::task::Task;

pub struct Executor {
    tasks: Mutex<Vec<Arc<Task>>>,
    next_id: AtomicU32,
    alive: AtomicUsize,
    spawned: AtomicU64,
}

#[derive(Clone, Copy)]
pub struct TaskInfo {
    pub id: u32,
    pub name: &'static str,
    pub state: &'static str,
    pub polls: u64,
}

impl Executor {
    pub const fn new() -> Self {
        Self {
            tasks: Mutex::new(Vec::new()),
            next_id: AtomicU32::new(1),
            alive: AtomicUsize::new(0),
            spawned: AtomicU64::new(0),
        }
    }

    /// Spawn a new task and return its id. The task starts ready.
    pub fn spawn(
        &'static self,
        name: &'static str,
        future: impl Future<Output = ()> + Send + 'static,
    ) -> u32 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let task = Task::new(id, name, alloc::boxed::Box::pin(future));
        self.tasks.with(|tasks| tasks.push(task));
        self.alive.fetch_add(1, Ordering::Relaxed);
        self.spawned.fetch_add(1, Ordering::Relaxed);
        id
    }

    /// Poll every ready task once. Returns the number of tasks that ran.
    pub fn run_ready(&self) -> usize {
        let ready: Vec<Arc<Task>> = self.tasks.with(|tasks| {
            tasks
                .iter()
                .filter(|task| task.is_ready())
                .cloned()
                .collect()
        });

        for task in &ready {
            if task.poll() {
                self.alive.fetch_sub(1, Ordering::Relaxed);
            }
        }

        ready.len()
    }

    /// Drop finished tasks from the task table and return how many were freed.
    pub fn reap(&self) -> usize {
        let before = self.tasks.with(|tasks| tasks.len());
        self.tasks
            .with(|tasks| tasks.retain(|task| !task.is_finished()));
        before - self.tasks.with(|tasks| tasks.len())
    }

    pub fn alive(&self) -> usize {
        self.alive.load(Ordering::Relaxed)
    }

    /// Abort a task by id. Returns `true` if it was running.
    pub fn kill(&self, id: u32) -> bool {
        let killed = self.tasks.with(|tasks| {
            tasks
                .iter()
                .find(|task| task.id == id)
                .map(|task| {
                    if task.is_finished() {
                        false
                    } else {
                        task.abort();
                        true
                    }
                })
                .unwrap_or(false)
        });
        if killed {
            self.alive.fetch_sub(1, Ordering::Relaxed);
        }
        killed
    }

    #[allow(dead_code)]
    pub fn total(&self) -> usize {
        self.tasks.with(|tasks| tasks.len())
    }

    pub fn spawned(&self) -> u64 {
        self.spawned.load(Ordering::Relaxed)
    }

    pub fn task_info(&self) -> Vec<TaskInfo> {
        self.tasks.with(|tasks| {
            tasks
                .iter()
                .map(|task| TaskInfo {
                    id: task.id,
                    name: task.name,
                    state: task.state().as_str(),
                    polls: task.polls.load(Ordering::Relaxed),
                })
                .collect()
        })
    }
}

/// The one and only executor.
pub static EXECUTOR: Executor = Executor::new();

/// Spawn a task on the global executor.
pub fn spawn(name: &'static str, future: impl Future<Output = ()> + Send + 'static) -> u32 {
    EXECUTOR.spawn(name, future)
}

/// Poll every ready task once; returns how many ran.
pub fn run_ready() -> usize {
    EXECUTOR.run_ready()
}
