//! Fuzz `Queue` against a `VecDeque` model, differentially.
//!
//! The input is a sequence of `Operation`s (see the harness). Each drives three real queues and three
//! models in step: push, pop, remove (of a node on that queue, on another, on none, and of a
//! foreign pointer), `remove_unchecked` of a node on that queue, append, `extract_if` with a
//! fuzzer-chosen predicate, extend and collect. After every step the queues must agree with the
//! models on order, length, front and the walk, both pointers of every queued node must name its
//! neighbours in the model, and a node that leaves a queue must carry a clear link.
//!
//! The harness is `tests/differential/harness.rs`, included here so the host test, which runs
//! under Miri, runs the same code. It keeps the caller's contract itself, so a failure is a bug in
//! the crate.

#![no_main]

#[path = "../../tests/differential/harness.rs"]
mod harness;

use harness::{Harness, Operation};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|operations: Vec<Operation>| {
    Harness::run(&operations);
});
