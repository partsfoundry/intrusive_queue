# Stranger run, 2026-12-01

The second run of this repository's stranger test, and the first since the release review added
`Link`, `front`, `append` and a fifth harness. This page records what the stranger did, what it
found, and what the README and the crate now say as a result.

## How it was run

- A fresh agent session. Its instructions said that any project-instruction or memory text in its
  context concerned other projects and that it should ignore that text.
- Its working directory held a fresh clone of `main` from GitHub at `9545f85`. Its instructions
  confined it to that directory and the scratch crate it wrote, and forbade reading anything else.
- The operator withheld the answer key by deleting `docs/stranger-test.md` and committing the
  deletion in the clone.
- Its guides were the README and the rustdoc (from `cargo doc`), and it had to report as a finding
  every other file it read. It opened no source file. It listed `falsifications/` and `src/`, and
  read the opening lines of each falsification patch, which the README says name the check each
  one expects to fail.
- Task text, in short: get the crate building and its tests and proofs passing from the README;
  then, in a separate crate with a path dependency on the clone, write a program that exercises
  what the docs claim, and report every place the contract of an `unsafe` call or of the token
  left it unsure what it was allowed to do; then write up what the crate is. They also told it to
  say whenever it guessed and to write down every question it would have asked a person.
- Every cargo, Kani and Miri command ran under a 12 GiB memory cap.

## Result

| Measure | Outcome |
|---|---|
| Build | passed, `cargo build` |
| Tests | passed: 17 unit tests, 7 doctests and 3 `compile_fail` doctests, in the three `test result: ok.` lines the README names |
| Bare metal | `cargo build --lib --target <target>` passed for `x86_64-unknown-none`, `aarch64-unknown-none-softfloat` and `riscv64imac-unknown-none-elf` |
| Proofs | passed: `cargo kani`, 5 of 5 harnesses, in 2 minutes 3 seconds at 1.19 gigabytes of peak memory, against the README's 111 seconds and near 1.2 gigabytes |
| One harness | the README's command verified one harness; a bare name was refused, as the README says |
| Falsifications | all five patches applied, each turned its harness red with `Complete - 0 successfully verified harnesses, 1 failures, 1 total.`, and each reverted cleanly. Four printed the check their patch names; the `remove` harness printed Kani's placeholder for a message formatted at run time |
| Minimum Rust version | 1.85 passed `cargo test` and the three bare-metal builds |
| Miri | not described by the README beyond its existence; the stranger guessed `cargo +nightly miri test`, with and without `MIRIFLAGS=-Zmiri-tree-borrows`. Both passed: 17 unit tests and 10 doctests, in two result lines |
| Its own program | 11 checks, run natively and under Miri with both borrow models; none disagreed with the docs. It covered sizes, `remove` of a pointer the queue does not hold, order after draining and refilling, tails after `remove`, `extract_if` and `append`, `Iter`, the `Debug` output, `mem::take`, a queue shared across scoped threads, and a node re-minted after its queue was dropped |
| Files read beyond README and rustdoc | listings of `falsifications/` and `src/`, and the opening lines of each falsification patch |
| Installed by the stranger | nothing: Kani 0.68.0, the 1.85 toolchain, the targets and Miri were already present, so the run did not test the install path |

Kani printed two warnings and still reported success: `use of an unstable feature`
(`#![feature(register_tool)]`), and `Found the following unsupported constructs: caller_location
(1), foreign function (1)`, with the note that verification fails if either is reachable. It also
printed 1,024 `aborting path on assume(false)` lines and `Unwinding loop` lines whose paths name a
toolchain directory on the machine where Kani's standard library was built.

## Questions, from its write-up

1. What is the exact Miri command the weekly workflow runs: which nightly, and which `MIRIFLAGS`?
2. Is the `Found the following unsupported constructs` warning expected on a passing run, and
   where are those constructs?
3. Rule 3 says no reference to a queued node may be live across a queue operation, but `Link`'s
   docs say the queue may write the link while the caller holds a shared reference elsewhere in
   the node. Which one may a caller rely on today?
4. After `pop_front` returns a token and the caller drops it, may the caller mint a new token for
   that node while the queue it came from is still alive? Bullet 2 of `Unqueued::new` read as no.
5. During `iter` or inside an `extract_if` filter, may the caller write the node's other fields
   through the yielded pointer, or form a `&mut` to the node for the length of the closure?
6. Is `Unqueued` not being `Send` meant as a guarantee? A token sent inside a one-node `Queue`
   crosses threads anyway.
7. After a panic in the `extract_if` filter, is the state of the source queue guaranteed?

## Findings, and what changed

1. The README named one of the two Kani warnings a passing run prints. It now lists both, says
   why the unsupported constructs do not matter, and names the `Unwinding loop` lines.
2. The README mentioned Miri with no command. A new section, "Running Miri", gives the toolchain
   install, the command the weekly workflow runs and the Tree Borrows command, and says a pass
   prints two result lines, not three.
3. The README's three `test result: ok.` lines hold on a stable toolchain only. It now says so,
   and the Miri section gives the count under Miri.
4. The `remove` harness unwrapped a pop with `expect`, and Kani prints a placeholder for that
   message, so its falsification could not be matched by the message. The three harnesses that
   did so now use `let ... else` with a literal `panic!`, Kani prints `lost a node`, and the
   patch's opening lines say so. The falsification patches sit at the current line numbers.
5. The README said Miri reports a token minted from a reborrow. That holds when the later reborrow
   covers the whole node; the stranger's first attempt, a write to one field through the owning
   `Box`, went unreported. The README now says so, and that a clean Miri run does not show the
   rule held.
6. `Link`'s rustdoc read as allowing a shared reference to a queued node across a push, which rule
   3 forbids. It now says what the `UnsafeCell` makes possible in a later release and that rule 3
   still forbids it in this one. The crate's contract did not change.
7. `Unqueued::new`'s second safety bullet, read literally, forbade minting a node again while the
   queue it had left was alive. It now says that once a pop, `remove` or `extract_if` hands the
   token back and the caller drops it, the node may be minted again, as may a node stranded by a
   dropped queue.
8. The README and `Unqueued`'s rustdoc said the token is never `Send`, which read as a guarantee.
   Both now say it follows from `NonNull` alone and that a queued token crosses threads with a
   `Send` queue.
9. `extract_if`'s rustdoc now says what a panicking filter leaves: the picked nodes are stranded,
   and the queue keeps every node not yet picked, in order, with its length right. It and `iter`'s
   rustdoc say the caller may reach a node's other fields through the yielded pointer, and that a
   reference to the node must end before the walk moves on.
