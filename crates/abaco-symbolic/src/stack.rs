// SPDX-License-Identifier: MIT OR Apache-2.0
//! Running recursive work on a thread with a large stack, as a guard: a panic inside is
//! turned into an error instead of taking the program down.

use std::thread;

/// Stack size for the worker, in bytes. The memory is only committed as it is used.
pub const STACK_BYTES: usize = 192 * 1024 * 1024;

/// Run `f` on a thread with a large stack. `Err` carries the panic message if it panicked.
/// If the thread cannot be created, `f` runs on the current thread.
pub fn run_big<T: Send>(f: impl FnOnce() -> T + Send) -> Result<T, String> {
    thread::scope(|s| {
        let spawned = thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn_scoped(s, f);
        match spawned {
            Ok(handle) => handle.join().map_err(|p| {
                if let Some(m) = p.downcast_ref::<&str>() {
                    (*m).to_string()
                } else if let Some(m) = p.downcast_ref::<String>() {
                    m.clone()
                } else {
                    "internal error".to_string()
                }
            }),
            Err(_) => Err("could not start a worker thread".to_string()),
        }
    })
}
