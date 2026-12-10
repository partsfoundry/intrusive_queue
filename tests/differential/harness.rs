//! The differential harness: a sequence of operations drives real [`Queue`]s and `VecDeque`
//! models in step, and after every step the two must agree on order, length, front and the walk.
//!
//! The fuzz target (`fuzz/fuzz_targets/differential.rs`) and the host test (`tests/differential.rs`,
//! which runs under Miri) include this one file, so both run the same code.
//!
//! The harness keeps its own side of the caller's contract, so that a failure means a bug in the
//! crate and not in the harness:
//!
//! - Every node is boxed once, up front, and its pointer is the one `Box::into_raw` returned. Every
//!   token and every read derives from it, and the boxes are freed only when the harness drops,
//!   after the last queue operation.
//! - The model records which queue each node is on. A token is minted only for a node the model
//!   says is on no queue, and only once a pop, a remove or an extract has handed the previous
//!   token back, or its queue was dropped or its extract panicked (rule 1). Such a stranded node
//!   may keep a stale link, so the clear-link check skips it until a queue clears it.
//! - No reference to a node is ever formed. Reads go through raw pointers, between queue
//!   operations (rule 3).
//!
//! A popped, removed or extracted node must leave with a clear link. The harness reads that link
//! through a raw pointer, which the `Link` layout allows (two optional pointers, the forward one
//! first, `None` as null). The same read checks both pointers of every queued node against the
//! model: the forward one names the node behind it, and the backward one the node ahead.

#![allow(dead_code)]

// The derive's generated code names the crate `arbitrary`; the fuzz crate reaches it through
// libfuzzer-sys, which re-exports it, so the host test needs no such dependency.
use core::ptr::NonNull;
use intrusive_queue::{Link, Node, Queue, Unqueued};
#[cfg(fuzzing)]
use libfuzzer_sys::arbitrary;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

/// How many nodes the arena holds. More than a few queues need, so a queue can grow long and many
/// nodes can be off every queue at once.
pub const NODES: usize = 12;

/// How many queues the harness drives.
pub const QUEUES: usize = 3;

/// The arena's node type: a link and the id the model tracks.
pub struct Item {
    link: Link<Item>,
    id: usize,
}

// SAFETY: `link` projects to the `link` field by `&raw mut`, forms no reference and does nothing
// else, which is the whole of the `Node` contract.
unsafe impl Node for Item {
    unsafe fn link(this: NonNull<Self>) -> NonNull<Link<Self>> {
        // SAFETY: `this` is a live node (the caller's promise), and a field of a non-null pointer
        // to a live value is non-null.
        unsafe { NonNull::new_unchecked(&raw mut (*this.as_ptr()).link) }
    }
}

/// Which nodes an `extract_if` takes.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(fuzzing, derive(arbitrary::Arbitrary))]
pub enum Rule {
    /// Every node.
    All,
    /// No node.
    Nothing,
    /// The node at queue position `p` when bit `p % 16` is set.
    Position(u16),
    /// The node with id `i` when bit `i % 16` is set.
    Id(u16),
}

impl Rule {
    fn picks(self, position: usize, id: usize) -> bool {
        match self {
            Rule::All => true,
            Rule::Nothing => false,
            Rule::Position(mask) => mask >> (position % 16) & 1 == 1,
            Rule::Id(mask) => mask >> (id % 16) & 1 == 1,
        }
    }
}

/// One step. Every index is taken modulo its range, so any bytes make a valid step.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(fuzzing, derive(arbitrary::Arbitrary))]
pub enum Operation {
    /// Push a node onto a queue, if the model says the node is on no queue; otherwise nothing.
    PushBack { queue: u8, node: u8 },
    /// Pop the front of a queue.
    PopFront { queue: u8 },
    /// Remove a node from a queue: the node may be on that queue, on another, or on none. When the
    /// model says the node is on that queue and `node`'s high bit is set, the step takes the
    /// constant-time `remove_unchecked` instead of the checked walk.
    Remove { queue: u8, node: u8 },
    /// Remove a pointer that names no arena node, which `remove` promises only to compare.
    RemoveForeign { queue: u8 },
    /// Append one queue to another (a no-operation when they are the same queue).
    Append { into: u8, from: u8 },
    /// Extract the nodes `rule` picks from a queue, check the extracted queue, and append it to
    /// another queue (the same one, to rotate).
    ExtractIf { queue: u8, into: u8, rule: Rule },
    /// Extend a queue with up to `count` nodes that are on no queue, starting the search at `first`.
    Extend { queue: u8, first: u8, count: u8 },
    /// Replace an empty queue with one collected from up to `count` nodes that are on no queue.
    Collect { queue: u8, first: u8, count: u8 },
    /// Run `extract_if` with a filter that panics on its `at % 8`-th visit (never, if the queue is
    /// shorter), catch the panic, and check the queue keeps the rest, in order, with its length
    /// right. The nodes already picked are stranded.
    ExtractIfPanic { queue: u8, at: u8, rule: Rule },
    /// Drop a queue that may still hold nodes, which strands them: they stay linked, no token
    /// exists for them, and they may be minted again.
    DropQueue { queue: u8 },
    /// For a node on no queue (stranded or not): mint a token, drop it unused, mint another and
    /// push that onto a queue.
    DropToken { queue: u8, node: u8 },
}

/// The payload the panicking filter unwinds with, so the harness can tell it from a real panic.
struct FilterPanic;

impl Operation {
    /// A step made from random words, for tests that have no fuzzer to choose one.
    pub fn from_word(word: u64) -> Operation {
        let byte = |shift: u32| (word >> shift) as u8;
        let (queue, other, node) = (byte(8), byte(16), byte(24));
        let mask = (word >> 32) as u16;
        let rule = match (word >> 48) % 4 {
            0 => Rule::All,
            1 => Rule::Nothing,
            2 => Rule::Position(mask),
            _ => Rule::Id(mask),
        };
        match byte(0) % 20 {
            0..=4 => Operation::PushBack { queue, node },
            5..=7 => Operation::PopFront { queue },
            8 | 9 => Operation::Remove { queue, node },
            10 => Operation::RemoveForeign { queue },
            11 | 12 => Operation::Append {
                into: queue,
                from: other,
            },
            13 | 14 => Operation::ExtractIf {
                queue,
                into: other,
                rule,
            },
            15 => Operation::Extend {
                queue,
                first: node,
                count: other % 6,
            },
            16 => Operation::Collect {
                queue,
                first: node,
                count: other % 6,
            },
            17 => Operation::ExtractIfPanic {
                queue,
                at: other,
                rule,
            },
            18 => Operation::DropQueue { queue },
            _ => Operation::DropToken { queue, node },
        }
    }
}

/// A queue index from a step's byte.
fn queue_of(index: u8) -> usize {
    usize::from(index) % QUEUES
}

/// The queues under test, their models, and the arena.
pub struct Harness {
    arena: Vec<NonNull<Item>>,
    queues: [Queue<Item>; QUEUES],
    model: [VecDeque<usize>; QUEUES],
    /// The queue each node is on, by the model.
    on: [Option<usize>; NODES],
    /// Nodes a dropped queue or a panicked `extract_if` left linked: on no queue for minting, but
    /// their links may be set, so the cleared-link check skips them until a queue clears one.
    stranded: [bool; NODES],
}

impl Harness {
    pub fn new() -> Self {
        assert_eq!(
            size_of::<Link<Item>>(),
            size_of::<[Option<NonNull<Item>>; 2]>(),
            "the link-clear check reads the link as two optional pointers"
        );
        let arena = (0..NODES)
            .map(|id| {
                let node = Box::new(Item {
                    link: Link::new(),
                    id,
                });
                NonNull::new(Box::into_raw(node)).expect("Box::into_raw is never null")
            })
            .collect();
        Self {
            arena,
            queues: [const { Queue::new() }; QUEUES],
            model: [const { VecDeque::new() }; QUEUES],
            on: [None; NODES],
            stranded: [false; NODES],
        }
    }

    /// The id stored in a node, read through its pointer.
    fn id_of(pointer: NonNull<Item>) -> usize {
        // SAFETY: every pointer the queues yield names an arena node, live until the harness
        // drops, and this read happens between queue operations (rule 3).
        unsafe { (*pointer.as_ptr()).id }
    }

    /// The node's two pointers, forward then backward.
    fn pointers_of(pointer: NonNull<Item>) -> [Option<NonNull<Item>>; 2] {
        // SAFETY: the node is live; `link` projects without a reference, and `Link<Item>` is two
        // optional pointers wide, forward first (`repr(C)`, and the size asserted in `new`), so
        // reading it as two is a plain typed read between queue operations (rule 3).
        unsafe { core::ptr::read(Item::link(pointer).as_ptr().cast()) }
    }

    /// Whether the node's link holds no pointer, forward or backward.
    fn link_is_clear(pointer: NonNull<Item>) -> bool {
        Self::pointers_of(pointer) == [None, None]
    }

    /// A token for a node the model says is on no queue, and the model's note that it is now on
    /// `queue`.
    fn mint(&mut self, queue: usize, node: usize) -> Unqueued<Item> {
        assert!(
            self.on[node].is_none(),
            "harness bug: minting for a queued node"
        );
        self.on[node] = Some(queue);
        self.stranded[node] = false;
        // SAFETY: the node is boxed and live until the harness drops; the model says it is on no
        // queue and the previous token, if any, was handed back and dropped; the pointer is the
        // one `Box::into_raw` returned; the harness forms no reference to it.
        unsafe { Unqueued::new(self.arena[node]) }
    }

    /// Take a token back: the node is on no queue, and its link must be clear.
    fn receive(&mut self, token: Unqueued<Item>) -> usize {
        let id = Self::id_of(token.as_non_null());
        assert!(
            Self::link_is_clear(token.as_non_null()),
            "node {id} left a queue with a link still set"
        );
        self.on[id] = None;
        self.stranded[id] = false;
        id
    }

    /// Up to `count` nodes on no queue, scanning from `first`, in scan order.
    fn free_nodes(&self, first: u8, count: u8) -> Vec<usize> {
        (0..NODES)
            .map(|offset| (usize::from(first) + offset) % NODES)
            .filter(|&node| self.on[node].is_none())
            .take(usize::from(count))
            .collect()
    }

    /// Run one step, then check everything.
    pub fn step(&mut self, operation: Operation) {
        match operation {
            Operation::PushBack { queue, node } => {
                let (queue, node) = (queue_of(queue), usize::from(node) % NODES);
                if self.on[node].is_none() {
                    let token = self.mint(queue, node);
                    self.queues[queue].push_back(token);
                    self.model[queue].push_back(node);
                }
            }
            Operation::PopFront { queue } => {
                let queue = queue_of(queue);
                let expected = self.model[queue].pop_front();
                let got = self.queues[queue].pop_front().map(|t| self.receive(t));
                assert_eq!(got, expected, "pop_front on queue {queue}");
            }
            Operation::Remove { queue, node } => self.remove(queue, node),
            Operation::RemoveForeign { queue } => {
                let queue = queue_of(queue);
                let got = self.queues[queue].remove(NonNull::dangling());
                assert!(got.is_none(), "remove of a foreign pointer found a node");
            }
            Operation::Append { into, from } => self.append(into, from),
            Operation::ExtractIf { queue, into, rule } => self.extract_if(queue, into, rule),
            Operation::Extend {
                queue,
                first,
                count,
            } => self.extend(queue, first, count),
            Operation::Collect {
                queue,
                first,
                count,
            } => self.collect(queue, first, count),
            Operation::ExtractIfPanic { queue, at, rule } => self.extract_if_panic(queue, at, rule),
            Operation::DropQueue { queue } => {
                let queue = queue_of(queue);
                // Assigning drops the old queue, nodes and all.
                self.queues[queue] = Queue::new();
                for id in self.model[queue].drain(..) {
                    self.on[id] = None;
                    self.stranded[id] = true;
                }
            }
            Operation::DropToken { queue, node } => self.drop_token(queue, node),
        }
        self.probe_tails();
        self.check();
    }

    fn remove(&mut self, queue: u8, node: u8) {
        let unchecked = node & 0x80 != 0;
        let (queue, node) = (queue_of(queue), usize::from(node) % NODES);
        let expected = self.model[queue]
            .iter()
            .position(|&id| id == node)
            .and_then(|index| self.model[queue].remove(index));
        let victim = self.arena[node];
        let got = if unchecked && expected.is_some() {
            // SAFETY: the model says `victim` is on this queue.
            Some(unsafe { self.queues[queue].remove_unchecked(victim) })
        } else {
            self.queues[queue].remove(victim)
        };
        let got = got.map(|t| self.receive(t));
        assert_eq!(got, expected, "remove of node {node} from queue {queue}");
    }

    fn append(&mut self, into: u8, from: u8) {
        let (into, from) = (queue_of(into), queue_of(from));
        if into != from {
            let mut taken = core::mem::take(&mut self.queues[from]);
            self.queues[into].append(&mut taken);
            assert!(taken.is_empty(), "append left its source non-empty");
            self.queues[from] = taken;
            let moved: Vec<usize> = self.model[from].drain(..).collect();
            for &node in &moved {
                self.on[node] = Some(into);
            }
            self.model[into].extend(moved);
        }
    }

    fn extract_if(&mut self, queue: u8, into: u8, rule: Rule) {
        let (queue, into) = (queue_of(queue), queue_of(into));
        let before: Vec<usize> = self.model[queue].iter().copied().collect();
        let mut visits = Vec::new();
        let mut extracted = self.queues[queue].extract_if(|node| {
            let id = Self::id_of(node);
            let position = visits.len();
            visits.push(id);
            rule.picks(position, id)
        });
        assert_eq!(
            visits, before,
            "extract_if must visit each node once, in order"
        );
        let (picked, kept): (Vec<_>, Vec<_>) = before
            .iter()
            .copied()
            .enumerate()
            .partition(|&(position, id)| rule.picks(position, id));
        let picked: Vec<usize> = picked.into_iter().map(|(_, id)| id).collect();
        let kept: VecDeque<usize> = kept.into_iter().map(|(_, id)| id).collect();
        self.model[queue] = kept;
        // The extracted queue is checked as a queue in its own right.
        check_queue(
            &extracted,
            &picked.iter().copied().collect(),
            "extracted queue",
        );
        self.queues[into].append(&mut extracted);
        assert!(
            extracted.is_empty(),
            "append left the extracted queue non-empty"
        );
        for &node in &picked {
            self.on[node] = Some(into);
        }
        self.model[into].extend(picked);
    }

    fn extend(&mut self, queue: u8, first: u8, count: u8) {
        let queue = queue_of(queue);
        let nodes = self.free_nodes(first, count);
        let tokens: Vec<_> = nodes.iter().map(|&node| self.mint(queue, node)).collect();
        self.queues[queue].extend(tokens);
        self.model[queue].extend(nodes);
    }

    fn collect(&mut self, queue: u8, first: u8, count: u8) {
        let queue = queue_of(queue);
        if self.model[queue].is_empty() {
            let nodes = self.free_nodes(first, count);
            let tokens: Vec<_> = nodes.iter().map(|&node| self.mint(queue, node)).collect();
            self.queues[queue] = tokens.into_iter().collect();
            self.model[queue].extend(nodes);
        }
    }

    fn extract_if_panic(&mut self, queue: u8, at: u8, rule: Rule) {
        let (queue, at) = (queue_of(queue), usize::from(at) % 8);
        let before: Vec<usize> = self.model[queue].iter().copied().collect();
        let mut visits = Vec::new();
        let queue_under_test = &mut self.queues[queue];
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            queue_under_test.extract_if(|node| {
                let id = Self::id_of(node);
                let position = visits.len();
                visits.push(id);
                if position == at {
                    // `resume_unwind` skips the panic hook, which under the fuzzer aborts.
                    resume_unwind(Box::new(FilterPanic));
                }
                rule.picks(position, id)
            })
        }));
        // The nodes before position `at` were each picked or kept; from `at` on, none was
        // touched. With no panic, `at` is past the end and the whole queue was walked.
        let walked = if outcome.is_ok() { before.len() } else { at };
        if let Err(payload) = &outcome {
            assert!(payload.is::<FilterPanic>(), "an unexpected panic payload");
        }
        let visited = if outcome.is_ok() {
            before.len()
        } else {
            at + 1
        };
        assert_eq!(visits, before[..visited], "extract_if visit order");
        let mut kept: VecDeque<usize> = VecDeque::new();
        for (position, &id) in before.iter().enumerate() {
            if position < walked && rule.picks(position, id) {
                // Picked: it left in the extracted queue, which is dropped here, so the
                // node is stranded.
                self.on[id] = None;
                self.stranded[id] = true;
            } else {
                kept.push_back(id);
            }
        }
        self.model[queue] = kept;
        drop(outcome);
    }

    fn drop_token(&mut self, queue: u8, node: u8) {
        let (queue, node) = (queue_of(queue), usize::from(node) % NODES);
        if self.on[node].is_none() {
            // SAFETY: as in `mint`: boxed, live, on no queue, from the owning pointer. This
            // token is dropped unused, which leaves the node on no queue, so the next
            // `mint` is a fresh one for the same node.
            drop(unsafe { Unqueued::new(self.arena[node]) });
            let token = self.mint(queue, node);
            self.queues[queue].push_back(token);
            self.model[queue].push_back(node);
        }
    }

    /// The tail is where the next push lands. For each queue, if a node is on no queue, push it,
    /// require that the walk now ends with it and agrees with the model plus that node, then
    /// remove it with `remove_unchecked` and require the queue to match the model again. This
    /// reads the tail pointer through its effect, so a stale tail shows as a node linked after the
    /// wrong one, and the removal reads the probe's backward pointer, so a stale one shows as a
    /// queue that no longer matches its model.
    fn probe_tails(&mut self) {
        let Some(node) = (0..NODES).find(|&node| self.on[node].is_none()) else {
            return;
        };
        for index in 0..QUEUES {
            // SAFETY: as in `mint`; the node is taken back below before any other use.
            let token = unsafe { Unqueued::new(self.arena[node]) };
            self.queues[index].push_back(token);
            let mut expected = self.model[index].clone();
            expected.push_back(node);
            check_queue(
                &self.queues[index],
                &expected,
                &format!("queue {index} after a probe push"),
            );
            // SAFETY: the probe node was just pushed onto this queue, as its tail.
            let token = unsafe { self.queues[index].remove_unchecked(self.arena[node]) };
            assert!(
                Self::link_is_clear(token.as_non_null()),
                "the probe node left queue {index} with a link set"
            );
            // Cleared by `remove_unchecked`: the node is no longer stranded, if it was.
            self.stranded[node] = false;
        }
    }

    /// Every queue agrees with its model, and every node on no queue has a clear link.
    pub fn check(&self) {
        for (index, (queue, model)) in self.queues.iter().zip(&self.model).enumerate() {
            check_queue(queue, model, &format!("queue {index}"));
            let at = |position: Option<usize>| {
                position
                    .and_then(|p| model.get(p))
                    .map(|&id| self.arena[id])
            };
            for (position, &id) in model.iter().enumerate() {
                assert_eq!(
                    Self::pointers_of(self.arena[id]),
                    [at(position.checked_add(1)), at(position.checked_sub(1))],
                    "node {id} at position {position} of queue {index}: forward and backward pointers"
                );
            }
        }
        for (node, on) in self.on.iter().enumerate() {
            let listed = self.model.iter().filter(|m| m.contains(&node)).count();
            assert_eq!(
                listed,
                usize::from(on.is_some()),
                "harness bug: node {node} bookkeeping"
            );
            if on.is_none() && !self.stranded[node] {
                assert!(
                    Self::link_is_clear(self.arena[node]),
                    "node {node} is on no queue but its link is set"
                );
            }
        }
    }

    /// Run a whole sequence, then pop every queue empty against its model.
    pub fn run(operations: &[Operation]) {
        let mut harness = Self::new();
        for &operation in operations {
            harness.step(operation);
        }
        for queue in 0..QUEUES {
            while let Some(expected) = harness.model[queue].pop_front() {
                let got = harness.queues[queue]
                    .pop_front()
                    .map(|t| harness.receive(t));
                assert_eq!(got, Some(expected), "final drain of queue {queue}");
            }
            assert!(harness.queues[queue].pop_front().is_none());
        }
        harness.check();
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        for &node in &self.arena {
            // SAFETY: each pointer came from `Box::into_raw` in `new` and is freed only here. A
            // queue may still link some nodes, but queues have no `Drop` and nothing reads them
            // again.
            drop(unsafe { Box::from_raw(node.as_ptr()) });
        }
    }
}

/// One queue against its model: length, emptiness, front, the walk, its size hint, a clone of the
/// walk and the `IntoIterator` form.
fn check_queue(queue: &Queue<Item>, model: &VecDeque<usize>, what: &str) {
    assert_eq!(queue.len(), model.len(), "{what}: len");
    assert_eq!(queue.is_empty(), model.is_empty(), "{what}: is_empty");
    assert_eq!(
        queue.front().map(Harness::id_of),
        model.front().copied(),
        "{what}: front"
    );
    // `take(len + 1)` makes a cyclic chain fail the length check instead of hanging the run.
    let walked: Vec<usize> = queue
        .iter()
        .take(model.len() + 1)
        .map(Harness::id_of)
        .collect();
    let expected: Vec<usize> = model.iter().copied().collect();
    assert_eq!(walked, expected, "{what}: iter order");
    let mut walk = queue.iter();
    assert_eq!(walk.len(), model.len(), "{what}: iter len");
    assert_eq!(
        walk.size_hint(),
        (model.len(), Some(model.len())),
        "{what}: size_hint"
    );
    let first = walk.next();
    assert_eq!(
        first.map(Harness::id_of),
        model.front().copied(),
        "{what}: iter first"
    );
    let rest = walk.clone();
    assert_eq!(
        rest.len(),
        model.len().saturating_sub(1),
        "{what}: iter len after one"
    );
    assert_eq!(
        rest.take(model.len() + 1).count(),
        model.len().saturating_sub(1),
        "{what}: cloned walk count"
    );
    assert_eq!(
        walk.by_ref().take(model.len() + 1).count(),
        model.len().saturating_sub(1)
    );
    assert!(walk.next().is_none(), "{what}: the walk is fused");
    let into: Vec<usize> = IntoIterator::into_iter(queue)
        .take(model.len() + 1)
        .map(Harness::id_of)
        .collect();
    assert_eq!(into, expected, "{what}: into_iter order");
}
