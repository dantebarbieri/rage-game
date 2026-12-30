//! Work that holds up its thread, kept away from the runtime.

use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::task::block_in_place;

/// Run `work`, which waits for the disk or thinks for a while, on this thread
/// after handing the runtime's other tasks to another one.
///
/// A small container has a single worker thread. Blocking it stops everything,
/// including the accounts client's transactions in the same database, so a save
/// that waited there for one of them to finish would wait in vain.
///
/// There is no `await` here: a room stays locked and its moves stay in order. A
/// current-thread runtime, which only tests use, has no other thread to hand
/// tasks to, so there the work just runs.
pub fn blocking<T>(work: impl FnOnce() -> T) -> T {
    match Handle::try_current().map(|h| h.runtime_flavor()) {
        Ok(RuntimeFlavor::MultiThread) => block_in_place(work),
        _ => work(),
    }
}
