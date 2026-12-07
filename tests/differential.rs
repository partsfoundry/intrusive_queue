//! The differential harness replayed without a fuzzer: fixed sequences and seeded pseudo-random
//! ones. The same file runs under Miri (`cargo +nightly miri test`), which checks the aliasing
//! rules as well as the behaviour. The fuzz target in `fuzz/` includes the same harness.

#[path = "differential/harness.rs"]
mod harness;

use harness::{Harness, Op, Rule};

/// The same walk the fuzz seeds take: fill, pop, remove, join, extract, drain and refill.
#[test]
fn a_fixed_sequence_agrees_with_the_model() {
    let push = |queue, node| Op::PushBack { queue, node };
    let ops = [
        push(0, 0),
        push(0, 1),
        push(0, 2),
        push(1, 3),
        push(1, 4),
        push(0, 1), // already queued: skipped
        Op::Remove { queue: 0, node: 1 },
        Op::Remove { queue: 0, node: 1 }, // now on no queue
        Op::Remove { queue: 0, node: 3 }, // on the other queue
        Op::RemoveForeign { queue: 1 },
        Op::Append { into: 0, from: 1 },
        Op::Append { into: 2, from: 1 }, // an empty source
        Op::ExtractIf {
            queue: 0,
            into: 2,
            rule: Rule::Position(0b0101),
        },
        Op::ExtractIf {
            queue: 2,
            into: 2,
            rule: Rule::Id(0b1_0100),
        },
        Op::ExtractIf {
            queue: 0,
            into: 1,
            rule: Rule::All,
        },
        Op::PopFront { queue: 1 },
        Op::PopFront { queue: 1 },
        Op::PopFront { queue: 1 },
        Op::PopFront { queue: 1 },
        Op::Extend {
            queue: 0,
            first: 5,
            count: 4,
        },
        Op::Collect {
            queue: 1,
            first: 9,
            count: 3,
        },
        Op::Append { into: 0, from: 0 }, // the same queue: skipped
        Op::ExtractIf {
            queue: 0,
            into: 1,
            rule: Rule::Nothing,
        },
    ];
    Harness::run(&ops);
}

/// Drained to empty and refilled, where a stale tail would show.
#[test]
fn draining_and_refilling_agrees_with_the_model() {
    let mut ops = Vec::new();
    for round in 0..4 {
        for node in 0..3 {
            ops.push(Op::PushBack { queue: 0, node });
        }
        ops.push(Op::Remove {
            queue: 0,
            node: round % 3,
        });
        ops.extend([Op::PopFront { queue: 0 }; 3]);
    }
    Harness::run(&ops);
}

/// Seeded pseudo-random sequences, fewer and shorter under Miri.
#[test]
fn pseudo_random_sequences_agree_with_the_model() {
    let (sequences, length) = if cfg!(miri) { (3, 60) } else { (3000, 300) };
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..sequences {
        let ops: Vec<Op> = (0..length)
            .map(|_| {
                // xorshift64*
                state ^= state >> 12;
                state ^= state << 25;
                state ^= state >> 27;
                Op::from_word(state.wrapping_mul(0x2545_f491_4f6c_dd1d))
            })
            .collect();
        Harness::run(&ops);
    }
}
