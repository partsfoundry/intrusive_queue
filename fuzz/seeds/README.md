# Fuzz seeds

Inputs the `differential` target starts from, committed on purpose. Each is a sequence of `Operation`s
in the encoding `arbitrary` reads. Pass the directory as a read-only corpus after the target's own
scratch corpus:

```sh
cargo +nightly fuzz run differential fuzz/corpus/differential fuzz/seeds/differential
```

| Seed | What it covers |
|---|---|
| `push-pop-drain` | pushes, a pop to empty, a pop of an empty queue, a push after the drain |
| `remove-all-cases` | remove of a node on the queue, of one just removed, of one on another queue, and of a foreign pointer |
| `append-and-rotate` | appends between queues, then an extract that rotates its own queue |
| `extract-if` | `extract_if` by position, by id, taking every node and taking none |
| `extend-and-collect` | `extend` and `collect` from nodes on no queue, with the queues drained between |
| `extract-if-panics` | an `extract_if` filter that panics on the first visit, in the middle and past the end, then the stranded nodes minted again |
| `strand-and-remint` | dropping queues that hold nodes, dropping a token unused, and minting the stranded nodes again by push, extend and collect |
