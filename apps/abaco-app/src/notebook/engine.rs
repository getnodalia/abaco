// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ábaco's symbolic kernel on a worker thread. The window sends [`Job`]s and folds in
//! [`Reply`]s; nothing here is drawn, and nothing the kernel does can block the window.
//!
//! One kernel lives for the whole session, so definitions made by one cell are there for the
//! next. A run is stopped by setting the kernel's cancel flag from the window's thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

use abaco_symbolic::kernel::Kernel;
use abaco_symbolic::session::{evaluate_cell, manipulate_frame, Output};

/// What the window asks for.
#[derive(Debug)]
pub enum Job {
    /// Evaluate the source of one cell.
    Run { cell: u64, source: String },
    /// Forget every definition.
    Reset,
    /// A new frame of a `Manipulate` (`source`, as its cell showed it) with the controls at
    /// `values`.
    Frame {
        cell: u64,
        source: String,
        values: Vec<f64>,
    },
}

/// What the kernel answers.
#[derive(Debug)]
pub enum Reply {
    /// A cell finished.
    Finished(Box<Finished>),
    /// The definitions were forgotten.
    Reset,
    /// A frame of a `Manipulate`, or why there is none.
    Frame {
        cell: u64,
        result: Result<Box<Output>, String>,
    },
}

#[derive(Debug)]
pub struct Finished {
    pub cell: u64,
    /// The value (`None`: nothing to show), or the error with its position.
    pub result: Result<Option<Output>, String>,
    pub millis: u64,
    /// The person stopped the run.
    pub stopped: bool,
}

/// The kernel's thread has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerGone;

/// The worker thread and the channels to it.
pub struct NotebookEngine {
    tx: Sender<Job>,
    rx: Receiver<Reply>,
    cancel: Arc<AtomicBool>,
    in_flight: usize,
}

impl NotebookEngine {
    /// Starts the worker. `wake` is called after every reply so the window repaints.
    pub fn spawn(wake: impl Fn() + Send + 'static) -> std::io::Result<NotebookEngine> {
        let (tx, jobs) = channel::<Job>();
        let (replies, rx) = channel::<Reply>();
        let mut kernel = Kernel::new();
        let cancel = kernel.cancel_flag();
        let flag = cancel.clone();
        std::thread::Builder::new()
            .name("abaco-notebook".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let reply = handle(&mut kernel, &flag, job);
                    if replies.send(reply).is_err() {
                        return;
                    }
                    wake();
                }
            })?;
        Ok(NotebookEngine {
            tx,
            rx,
            cancel,
            in_flight: 0,
        })
    }

    /// Sends a job. An error means the worker is gone.
    pub fn send(&mut self, job: Job) -> Result<(), WorkerGone> {
        if matches!(job, Job::Run { .. }) {
            self.cancel.store(false, Ordering::Relaxed);
        }
        self.tx.send(job).map_err(|_| WorkerGone)?;
        self.in_flight += 1;
        Ok(())
    }

    /// Asks the run in progress to stop at its next step.
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Takes the replies that have arrived.
    pub fn poll(&mut self) -> Vec<Reply> {
        let mut out = Vec::new();
        while let Ok(reply) = self.rx.try_recv() {
            self.in_flight = self.in_flight.saturating_sub(1);
            out.push(reply);
        }
        out
    }

    /// Jobs sent and not yet answered.
    pub fn in_flight(&self) -> usize {
        self.in_flight
    }
}

fn handle(kernel: &mut Kernel, cancel: &AtomicBool, job: Job) -> Reply {
    match job {
        Job::Run { cell, source } => {
            let start = Instant::now();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                evaluate_cell(kernel, &source)
            }));
            let result = outcome
                .unwrap_or_else(|_| Err("Something went wrong inside the kernel.".to_owned()));
            Reply::Finished(Box::new(Finished {
                cell,
                stopped: result.is_err() && cancel.load(Ordering::Relaxed),
                result,
                millis: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
            }))
        }
        Job::Frame {
            cell,
            source,
            values,
        } => {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                manipulate_frame(kernel, &source, &values)
            }));
            let result = outcome
                .unwrap_or_else(|_| Err("Something went wrong inside the kernel.".to_owned()))
                .map(Box::new);
            Reply::Frame { cell, result }
        }
        Job::Reset => {
            kernel.own.clear();
            kernel.down.clear();
            kernel.output.clear();
            kernel.history.clear();
            Reply::Reset
        }
    }
}
