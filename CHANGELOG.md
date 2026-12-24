# Changelog

Dates are UTC. One line per release, what changed and why, so a reader of the diff has the
sentence beside it.

## 0.1.0-pre.2

- `Queue::remove_unchecked` takes a node the caller promises is on the queue out of it in constant
  time, as the BSD `TAILQ_REMOVE` does, for a caller that cannot afford the checked `remove`'s walk
  from the head. `remove` stays for a pointer the caller cannot vouch for.
- `Link` carries a pointer to the node ahead as well as the node behind, so it is two pointers wide
  instead of one. That pointer is what makes the constant-time removal possible.

## 0.1.0-pre.1

- First version.
- `Node::link` now projects to an opaque `Link<T>` field around an `UnsafeCell`, so the queue
  writes a link with no reference to the node and a shared reference to a queued node stays sound
  under both Miri borrow models.
- `Iter` is `Debug`, `Clone` and `ExactSizeIterator`, with an exact `size_hint`.
- `Queue` implements `Extend` and `FromIterator` of `Unqueued` tokens, and `&Queue` is
  `IntoIterator`, so a queue collects and loops like a standard collection.
- `Queue::front` names the head without taking it, and `Queue::append` joins two queues in
  constant time.
- `Queue<T>` is `Sync` when `T` is, as `LinkedList<T>` is.
- The examples return errors with `?` instead of unwrapping.
- The `T: Node` bound moves from the structs to the impl blocks that need it.
- `Unqueued::new` says that once the caller drops a token a queue handed back, it may mint the
  node again, which its safety text had read as forbidding while the queue it left was alive. `Link` no
  longer reads as allowing a shared reference to a queued node across a queue operation, which
  rule 3 forbids.

## BUGS

- The template's lag check guards the CI pin, not this file; a change that matters to a user of
  the crate belongs in a release line here.
