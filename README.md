# intrusive_queue

[![check](https://github.com/partsfoundry/intrusive_queue/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/partsfoundry/intrusive_queue/actions/workflows/ci.yml?query=branch%3Amain)
[![proofs](https://github.com/partsfoundry/intrusive_queue/actions/workflows/proofs.yml/badge.svg?branch=main)](https://github.com/partsfoundry/intrusive_queue/actions/workflows/proofs.yml?query=branch%3Amain)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/partsfoundry/intrusive_queue#license)
[![minimum Rust version](https://img.shields.io/badge/rust-1.85%2B-blue.svg)](https://github.com/partsfoundry/intrusive_queue/blob/main/Cargo.toml)

An intrusive first in, first out queue. The link lives inside the node, so a push and a pop
cannot allocate or fail, and a pop hands back the node itself. The queue is two pointers and a
count, each node's link is two pointers, and the queue owns none of its nodes. A node the caller
knows is on a queue leaves it in constant time, wherever it stands. That makes a push legal where allocation is not, such as an
interrupt handler or a scheduler's run queue.

The crate is `no_std`, has no dependencies, and is dual licensed `MIT OR Apache-2.0`. Six Kani
harnesses prove its list logic, and each carries a falsification patch that shows what turns it
red.

## EXAMPLES

The crate is not on crates.io. Add it from its pre-release tag:

```toml
intrusive_queue = { git = "https://github.com/partsfoundry/intrusive_queue", tag = "v0.1.0-pre.2" }
```

Then, a run queue: threads leave in the order they arrived.

```rust
use core::ptr::NonNull;
use intrusive_queue::{Link, Node, Queue, Unqueued};

struct Thread {
    id: u32,
    link: Link<Thread>,
}

// SAFETY: `link` projects to the `link` field by `&raw mut`, forms no reference and does nothing
// else, which is the whole of the `Node` contract.
unsafe impl Node for Thread {
    unsafe fn link(this: NonNull<Self>) -> NonNull<Link<Self>> {
        // SAFETY: `this` is a live node (the caller's promise), and a field of a non-null pointer
        // to a live value is non-null.
        unsafe { NonNull::new_unchecked(&raw mut (*this.as_ptr()).link) }
    }
}

let a = NonNull::new(Box::into_raw(Box::new(Thread { id: 1, link: Link::new() }))).ok_or("null box")?;
let b = NonNull::new(Box::into_raw(Box::new(Thread { id: 2, link: Link::new() }))).ok_or("null box")?;
let mut ready: Queue<Thread> = Queue::new();
// SAFETY: live boxed nodes on no queue, minted from their owning pointers, freed below.
let (token_a, token_b) = unsafe { (Unqueued::new(a), Unqueued::new(b)) };
ready.push_back(token_a);
ready.push_back(token_b);

let first = ready.pop_front().ok_or("empty queue")?;
ready.push_back(first);
let order: Vec<u32> = core::iter::from_fn(|| ready.pop_front())
    // SAFETY: each token names one of the two live boxed nodes.
    .map(|token| unsafe { (*token.as_ptr()).id })
    .collect();
assert_eq!(order, vec![2, 1]);
// SAFETY: both came from `Box::into_raw`, and the queue is empty, so nothing reaches them.
unsafe { drop((Box::from_raw(a.as_ptr()), Box::from_raw(b.as_ptr()))) };
# Ok::<(), &str>(())
```

## What is proven

Six Kani harnesses in `src/lib.rs` drive the real `Queue` against a model of an array and two
counters. Each also checks the link invariant: walking forward from the head, every node's
backward pointer names the node before it, the walk ends at the tail, and it meets as many nodes
as the count.

- Any interleaving of pushes and pops is first in, first out and lossless. Over six symbolic steps
  and three nodes, the queue hands nodes back in push order. It agrees with the model on its length
  and emptiness at every step, and Kani checks that no step follows a stale link.
- A popped node leaves with a clear link, whichever node it was and however many followed it.
- `remove` of any node, or of one the queue does not hold, from a queue of up to three takes out
  exactly that node with a clear link and keeps the rest in order. A later push comes out last.
- `remove_unchecked` of any node on a queue of up to three, refilled after a pop or not, takes out
  exactly that node with both its pointers clear and keeps the rest in order. A later push comes
  out last.
- `extract_if` with any choice of nodes from a queue of up to three shows the filter each node once
  in order, splits the queue into the picked and the kept with both in order, and leaves both
  tails right.
- `append` of a queue of up to two nodes to another of up to two leaves every node on the first in
  order and the second empty, and a later push onto either comes out of that one alone.

The harnesses cover the list logic. They do not cover the caller's contract: no proof here shows
that a caller kept a node alive or minted its token from the owning pointer. Miri covers the
aliasing side through the tests, and the repository's weekly workflow runs it; see
[Running Miri](#running-miri).

## What is fuzzed

One cargo-fuzz target, `differential` in `fuzz/`, drives three real queues and three `VecDeque`
models with the same sequence of operations. They must agree after every step. The operations are
push, pop, `append`, `extend`, `collect`, `extract_if` with a fuzzer-chosen predicate,
`remove_unchecked` of a queued node, and `remove` of a node on the queue, on another queue, on
none, or of a pointer that names no node.

Three more strand nodes and mint them again: an `extract_if` filter that panics, dropping a queue
that still holds nodes, and dropping a token unused.

Each step compares order, length, front and the walk, and both pointers of every queued node
against the model. The walk is bounded, so a cyclic chain fails an assertion and does not hang. A
node that leaves a queue must carry a clear link. A probe pushes a spare node and takes it off
again with `remove_unchecked`, which checks the tail and the probe's backward pointer. The harness owns a fixed arena of
boxed nodes and pushes only a node its model says is on no queue, so a failure is a bug in the
crate. The same harness runs as a host test, `tests/differential.rs`, so Miri checks the aliasing
rules over the same harness, on a smaller sample.

```sh
cargo +nightly fuzz run differential fuzz/corpus/differential fuzz/seeds/differential
```

The crate has `unsafe`, so the weekly fuzz workflow stays off for it: crash inputs are public.

## The caller's contract

A node carries a `Link` field and implements `Node`, an `unsafe` trait whose one method projects
from a pointer to the node to that field. The link keeps its pointer in an `UnsafeCell` behind a
private field, so the queue writes it without forming a reference to the rest of the node, and no
caller can write it at all. One `unsafe` call, `Unqueued::new`, mints a node into an `Unqueued` token. `Queue::push_back` consumes the
token and `Queue::pop_front` hands it back, as do `Queue::remove`, which takes one node from
anywhere in the queue, and `Queue::extract_if`, which takes every node a filter picks.
`Queue::remove_unchecked` hands back the token of a node the caller promises is on the queue, in
constant time.
`Queue::append` moves every node of one queue to the back of another, and `Queue::front` names the
oldest node without taking it.
`Queue::iter` walks the queued nodes oldest first and yields each as a `NonNull`, which the caller
dereferences under the same rules. The token is neither `Clone` nor `Copy`, so a second
push of the same node does not compile without a second `unsafe` mint.

The caller keeps three rules, and the documentation cites them by number:

1. A node is on at most one queue until popped. The token enforces this.
2. A node outlives its time on the queue. No type in the crate can check this, because the queue
   does not own its nodes. `Unqueued::new` states it once, where the caller mints the token.
3. The caller serializes all access to a queue and its links, and mints each token from the
   node's owning pointer, never from a reference.

Rule 3's second half is about pointer provenance. Mint the token from the pointer every later
access derives from: the one `Box::into_raw` returned, the pointer a table stores, or `&raw mut`
on a local the program does not name again. A token minted from a reborrow, such as
`NonNull::from(&mut *owner)`, dies at the owner's next `&mut` reborrow under Rust's aliasing
rules. The queue's next use of that token is then undefined behavior. Miri reports it under both
Stacked Borrows and Tree Borrows when the reborrow covers the whole node, such as
`&mut *owner` or passing `&mut owner` to a function. It may stay silent when the owner writes only
one field, so a clean Miri run does not show that the rule held. The test
`a_token_from_the_owning_pointer_survives_later_borrows` runs the safe shape.

A dropped token strands its node, and so does a dropped queue that still holds nodes: queuing
one again needs a fresh mint. `Queue` has no `Drop`, so a caller can move a queue by value through
`Default` and `core::mem::take`.

`Queue<T>` is `Send` only when `T` is, and `Sync` only when `T` is, as `LinkedList<T>` is.
`Link<T>` follows the same rule, so a node built on it is `Send` or `Sync` exactly when its other
fields are. `Unqueued<T>` is not `Send`, but only because `NonNull<T>` is not, and that is no
guarantee: a token pushed onto a queue crosses threads with the queue whenever `Queue<T>` is
`Send`.

## Building and testing

```sh
cargo test
rustup target add x86_64-unknown-none aarch64-unknown-none-softfloat riscv64imac-unknown-none-elf
cargo build --lib --target x86_64-unknown-none
cargo build --lib --target aarch64-unknown-none-softfloat
cargo build --lib --target riscv64imac-unknown-none-elf
```

The crate has no features, so a plain `cargo test` runs every unit test and doctest. A pass
prints three `test result: ok.` lines with no failures on a stable toolchain: the unit tests, then the doctests, then the
`compile_fail` doctests, which rustdoc runs on their own. They cover a double push (`E0382`), a
queue of `Rc` nodes sent to another thread (`E0277`) and a queue of `Cell` nodes shared with
another thread (`E0277`).

### Running the proofs

Install Kani first: run `cargo install --locked
kani-verifier --version 0.68.0`, then `cargo kani setup`. Setup downloads a model checker and
the Rust toolchain Kani pins, so it needs network access. Then run every harness:

```sh
cargo kani
```

The six harnesses take about six minutes of wall time (368 seconds) and peak near 2.6 gigabytes
of memory, as `/usr/bin/time` measured `cargo kani` on a Linux x86_64 host with other work running.
To run one harness, give its full path, because `--exact` refuses a bare name:

```sh
cargo kani --harness verification::a_popped_node_leaves_with_a_clear_link --exact
```

A passing run prints lines that look alarming and mean nothing:

- the warning `use of an unstable feature` for `#![feature(register_tool)]`;
- the warning `Found the following unsupported constructs: caller_location (1), foreign function
  (1)`, with the note that verification fails if one of them is reachable. Neither is reachable
  from a harness, and a reachable one would fail the run;
- many `aborting path on assume(false)` lines, which are paths Kani discards on purpose;
- `Unwinding loop` lines whose paths name a toolchain directory on another machine, where Kani's
  standard library was built. The answer is the last line, `Complete - 5 successfully verified harnesses, 0 failures, 5
total.`, and `cargo kani` exits 0.

### Running one falsification patch

Each file in `falsifications/` applies a small defect that turns its harness red. Apply one,
confirm the proof fails, then undo it with the same patch reversed:

```sh
patch -p1 --no-backup-if-mismatch < falsifications/verification.a_popped_node_leaves_with_a_clear_link.patch
cargo kani --harness verification::a_popped_node_leaves_with_a_clear_link --exact
patch -R -p1 --no-backup-if-mismatch < falsifications/verification.a_popped_node_leaves_with_a_clear_link.patch
```

The failing run prints
`Failed Checks: assertion failed: unsafe { read_link(token.as_non_null()) }.is_none()` and
`VERIFICATION:- FAILED`. It ends with
`Complete - 0 successfully verified harnesses, 1 failures, 1 total.`, and `cargo kani` exits 1. Each patch's opening lines name the
check it expects to fail.

### Running Miri

Miri checks the tests against Rust's aliasing rules. It needs a nightly toolchain with the `miri`
component. The weekly workflow runs the first command, under Stacked Borrows, Miri's default; the
second runs the same tests under Tree Borrows:

```sh
rustup toolchain install nightly --profile minimal --component miri
cargo +nightly miri test
MIRIFLAGS=-Zmiri-tree-borrows cargo +nightly miri test
```

The unit tests take a few seconds; the differential test adds about three minutes under Miri. A pass
prints three `test result: ok.` lines (the unit tests, the differential test and the doctests),
not four: under Miri, rustdoc counts the `compile_fail` doctests with the others.

## BUGS

- The checked `remove` walks from the head to find its node, because a node does not record which
  queue holds it: a queue moves by value, so a pointer to it would dangle. Only
  `remove_unchecked`, whose caller vouches for the node, is constant time.
- Nothing in the crate checks rule 2. Freeing a node that a queue still holds causes undefined
  behavior at the queue's next touch of it.
- The proofs stop at six steps over three nodes.

## How it differs from intrusive-collections

Read on 2026-12-15, against the version named here.

`intrusive-collections` 0.10.3 is the crate most people mean by an intrusive collection. It
carries a doubly linked list, a singly linked list, an exclusive-or linked list and a red-black
tree. Each node's link is a field of the crate's own link type. The `intrusive_adapter!` macro
generates an adapter that connects that field to the object. With `Box`, `Rc` or `Arc` it owns the
objects it holds, and dropping the collection drops what remains; a borrow or `UnsafeRef` pointer
makes it non-owning instead. Its API is safe, with `Cursor` and `CursorMut` for moving and changing
entries during a walk, and one object can sit in several collections at once when it carries a link
for each. Its default feature needs `alloc`. For a program with an allocator that wants a safe,
general library of intrusive containers, it is the better choice.

This crate is one container, the first in, first out queue. It owns nothing: an owner such as a
scheduler table keeps every node alive, and the queue is two pointers and a count. A node enters
through an `Unqueued` token that one `unsafe` call mints, and the token is neither `Clone` nor
`Copy`, so a second push of the same node fails to compile. `push_back` and `pop_front` take and
return that token and cannot allocate or fail. `remove` and `extract_if` take a node out from
anywhere; `remove` walks from the head, while `remove_unchecked` is constant time for a node the
caller vouches for. It has no cursor, no tree, no second link type and no way for one node to wait
on two queues at once. It requires `unsafe` from the caller at the mint, where
`intrusive-collections` offers a safe API.

Where this crate fits: a kernel or firmware queue whose nodes a table owns, a build with no
allocator, and a caller who wants a proof of the list logic rather than a mature general library.
The six Kani harnesses and their falsification patches are the part `intrusive-collections` does
not offer. The versions are the ones read, on the dates in
[docs/compared-crates.toml](https://github.com/partsfoundry/intrusive_queue/blob/main/docs/compared-crates.toml).

## Minimum Rust version

Rust 1.85, the first release with edition 2024. To check it, install the toolchain and its
bare-metal targets, then run the tests and all three bare-metal builds with `+1.85`:

```sh
rustup toolchain install 1.85 --profile minimal
rustup target add --toolchain 1.85 x86_64-unknown-none aarch64-unknown-none-softfloat riscv64imac-unknown-none-elf
cargo +1.85 test
cargo +1.85 build --lib --target x86_64-unknown-none
cargo +1.85 build --lib --target aarch64-unknown-none-softfloat
cargo +1.85 build --lib --target riscv64imac-unknown-none-elf
```

## License

Licensed under either of MIT (LICENSE-MIT) or Apache-2.0 (LICENSE-APACHE), at your option.
