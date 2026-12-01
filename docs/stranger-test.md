# The stranger cadence

The release's whole claim is that a stranger, given this repository and nothing else, can build
the crate and run its proofs from the README alone. A real agent runs that check on a
cadence, and the weekly `stranger cadence` job fails when the
last run is past 28 days.

What a run is:

1. Clone the repository fresh.
2. Follow the README and nothing else: build, test, and run the proofs.
   The README must name the build and test commands (with any feature a test target needs), the
   bare-metal build with `rustup target add`, the Kani install before the first `cargo kani`, how
   long the proofs take and how to run one harness, what a passing run prints that looks alarming,
   how to run and revert one falsification patch, and how to check the minimum Rust version.
   Each one it lacks is a finding.
3. Note every place the README lied, omitted, or assumed. Those are findings against the README,
   not against the stranger.
4. Record the date on the line below.

Last run: 2026-12-01

Result of that run: the stranger built the crate, passed 17 unit tests, 7 doctests and 3
`compile_fail` doctests, built it for the three bare-metal targets and at Rust 1.85, proved all
five Kani harnesses in about two minutes at about 1.2 gigabytes of peak memory, turned each harness
red with its falsification patch and reverted it, ran the tests under Miri with both borrow
models, and checked 11 claims of its own against the crate, all of which held, without reading any
source file. Kani, the 1.85 toolchain, the targets and Miri were already present, so the run did
not show whether an install from the README works. It found no wrong answer from the crate. It
found nine gaps in the README and rustdoc, among them a Miri command the README did not give and
two safety texts that read stricter or looser than the contract, and the change that recorded the
run fixed all nine. The full record is in [the run appendix](stranger-test-run-2026-12-01.md).
