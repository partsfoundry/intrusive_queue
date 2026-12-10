//! The differential harness replayed without a fuzzer: fixed sequences and seeded pseudo-random
//! ones. The same file runs under Miri (`cargo +nightly miri test`), which checks the aliasing
//! rules as well as the behavior. The fuzz target in `fuzz/` includes the same harness.

#[path = "differential/harness.rs"]
mod harness;

use harness::{Harness, Operation, Rule};

/// The same walk the fuzz seeds take: fill, pop, remove, join, extract, drain and refill, with one
/// removal by the constant-time path.
#[test]
fn a_fixed_sequence_agrees_with_the_model() {
    let push = |queue, node| Operation::PushBack { queue, node };
    let operations = [
        push(0, 0),
        push(0, 1),
        push(0, 2),
        push(1, 3),
        push(1, 4),
        push(0, 1), // already queued: skipped
        Operation::Remove { queue: 0, node: 1 },
        Operation::Remove { queue: 0, node: 1 }, // now on no queue
        Operation::Remove { queue: 0, node: 3 }, // on the other queue
        Operation::RemoveForeign { queue: 1 },
        // 132 is node 0 with the high bit set: on queue 0, so the constant-time removal.
        Operation::Remove {
            queue: 0,
            node: 132,
        },
        push(0, 0),
        Operation::Append { into: 0, from: 1 },
        Operation::Append { into: 2, from: 1 }, // an empty source
        Operation::ExtractIf {
            queue: 0,
            into: 2,
            rule: Rule::Position(0b0101),
        },
        Operation::ExtractIf {
            queue: 2,
            into: 2,
            rule: Rule::Id(0b1_0100),
        },
        Operation::ExtractIf {
            queue: 0,
            into: 1,
            rule: Rule::All,
        },
        Operation::PopFront { queue: 1 },
        Operation::PopFront { queue: 1 },
        Operation::PopFront { queue: 1 },
        Operation::PopFront { queue: 1 },
        Operation::Extend {
            queue: 0,
            first: 5,
            count: 4,
        },
        Operation::Collect {
            queue: 1,
            first: 9,
            count: 3,
        },
        Operation::Append { into: 0, from: 0 }, // the same queue: skipped
        Operation::ExtractIf {
            queue: 0,
            into: 1,
            rule: Rule::Nothing,
        },
    ];
    Harness::run(&operations);
}

/// Drained to empty and refilled, where a stale tail would show.
#[test]
fn draining_and_refilling_agrees_with_the_model() {
    let mut operations = Vec::new();
    for round in 0..4 {
        for node in 0..3 {
            operations.push(Operation::PushBack { queue: 0, node });
        }
        operations.push(Operation::Remove {
            queue: 0,
            node: round % 3,
        });
        operations.extend([Operation::PopFront { queue: 0 }; 3]);
    }
    Harness::run(&operations);
}

/// A filter that panics: the nodes already picked are stranded, the rest stay, in order, with the
/// length right. Run under Miri, this walks the unwind path too.
#[test]
fn a_panicking_extract_if_filter_keeps_the_rest_in_order() {
    let push = |node| Operation::PushBack { queue: 0, node };
    let operations = [
        push(0),
        push(1),
        push(2),
        push(3),
        push(4),
        // Picks position 0 and 1, then panics on position 3: nodes 0 and 1 are stranded, and
        // nodes 2, 3 and 4 stay.
        Operation::ExtractIfPanic {
            queue: 0,
            at: 3,
            rule: Rule::Position(0b0011),
        },
        Operation::PopFront { queue: 0 },
        // The panic comes on the first visit: nothing is picked.
        Operation::ExtractIfPanic {
            queue: 0,
            at: 0,
            rule: Rule::All,
        },
        // Past the end: no panic, the picked nodes are dropped with the extracted queue.
        Operation::ExtractIfPanic {
            queue: 0,
            at: 7,
            rule: Rule::Id(0b1_0000),
        },
        // The stranded nodes are minted again and pushed.
        push(0),
        push(1),
        Operation::ExtractIfPanic {
            queue: 1,
            at: 0,
            rule: Rule::All,
        }, // an empty queue
    ];
    Harness::run(&operations);
}

/// Dropping a queue that holds nodes strands them; minting them again and pushing them works, and
/// so does minting after a token was dropped unused.
#[test]
fn stranded_nodes_can_be_minted_again() {
    let push = |queue, node| Operation::PushBack { queue, node };
    let operations = [
        push(0, 0),
        push(0, 1),
        push(0, 2),
        push(1, 3),
        Operation::DropQueue { queue: 0 },
        Operation::DropQueue { queue: 2 }, // an empty queue
        Operation::DropToken { queue: 1, node: 1 },
        Operation::DropToken { queue: 1, node: 3 }, // on a queue: skipped
        Operation::Remove { queue: 1, node: 0 },    // a stranded node is on no queue
        push(2, 0),
        Operation::Extend {
            queue: 2,
            first: 0,
            count: 6,
        },
        Operation::DropQueue { queue: 1 },
        Operation::Collect {
            queue: 0,
            first: 0,
            count: 5,
        },
        Operation::Append { into: 0, from: 2 },
    ];
    Harness::run(&operations);
}

/// Seeded pseudo-random sequences, four seeds in four tests. Miri interprets on one thread, so it
/// runs a smaller sample (about three minutes in all) than the host does.
fn random_sequences(seed: u64) {
    let (sequences, length) = if cfg!(miri) { (3, 60) } else { (1000, 300) };
    let mut state = seed;
    for _ in 0..sequences {
        let operations: Vec<Operation> = (0..length)
            .map(|_| {
                // xorshift64*
                state ^= state >> 12;
                state ^= state << 25;
                state ^= state >> 27;
                Operation::from_word(state.wrapping_mul(0x2545_f491_4f6c_dd1d))
            })
            .collect();
        Harness::run(&operations);
    }
}

#[test]
fn pseudo_random_sequences_agree_with_the_model_first_seed() {
    random_sequences(0x9e37_79b9_7f4a_7c15);
}

#[test]
fn pseudo_random_sequences_agree_with_the_model_second_seed() {
    random_sequences(0xd1b5_4a32_d192_ed03);
}

#[test]
fn pseudo_random_sequences_agree_with_the_model_third_seed() {
    random_sequences(0x8cb9_2ba7_2f3d_8dd7);
}

#[test]
fn pseudo_random_sequences_agree_with_the_model_fourth_seed() {
    random_sequences(0x1234_5678_9abc_def1);
}
