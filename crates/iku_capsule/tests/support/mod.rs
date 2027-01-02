//! Shared checks for in-memory capsule operations.

use core::{
    pin::pin,
    task::{Context, Poll, Waker},
};

/// Memory operations must be sendable and complete on the first poll.
pub fn run_ready<F: Future + Send>(future: F) -> F::Output {
    let Poll::Ready(value) = pin!(future).poll(&mut Context::from_waker(Waker::noop())) else {
        panic!("memory operation waited")
    };
    value
}
