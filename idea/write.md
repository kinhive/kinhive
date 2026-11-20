# Write area — ideas

The write path is everything about changing what a Space holds: offering a
change, the owner's side putting it in order, and the recorded result every
holder then sees. This file says what must always be true there. How it is
done lives in the detail layer.

The model — what the app is, what a Space is, and the roles — opens `app.md`;
this file uses that vocabulary without restating it.

## Who may change a Space

- **The owner, and anyone the owner gives write to.** Write is a grant of its
  own, separate from every other: read does not imply it, holding a copy of
  the content does not imply it, and a member cannot hand it onward.
- **Collaboration exists, and it is revocable.** The owner can let others
  write — that is sharing the work, not sharing ownership — and can take the
  grant back.

## How a change becomes official

- **Nothing a writer sends is official until the owner's side puts it in
  order.** One Space has one line of history, and only the owner's side fixes
  a change's place in it. _(derived — needs owner confirmation)_
- **While the owner's side is away, writes wait.** A change offered in the
  owner's absence has no place in the history yet — that is a pause, not an
  error. _(derived — needs owner confirmation)_
- **A collision is recorded, not silently resolved.** When changes offered
  against the same state meet, there is no silent last-writer-wins: the
  history keeps a recorded copy of the conflict. _(derived — needs owner
  confirmation)_

## What a writer may reach

- **One Space, one shared copy.** Writers see the same Space: a change made
  by one writer is part of what the other writers and every reader get.
  There are no private lanes in which one writer's changes stay
  invisible to another.
- **A part of the Space, never the whole of it.** What a writer may change is
  a bounded piece, and the grant names its reach. _(derived — needs owner
  confirmation)_
- **The bound is on content, never on audience.** A Space has one history and
  one secret, so every reader of it sees everything it holds — a write cannot
  carve the Space into something only some members see. What must stay hidden
  from some holders is a separate Space.
- **Inside its reach, writing is destructive.** An overwrite can empty a file,
  and there is no undo on the write path. The protections are the bound itself
  and the recorded history — not a take-back. _(derived — needs owner
  confirmation)_
- **Removing what exists is a permission of its own.** It is handed out
  together with write by default, and a write grant can also be narrowed to
  create-only — adding new entries, never replacing what is there.
  _(derived — needs owner confirmation)_

## What revoking a writer means

- **The grant ends; the record stays.** Work not yet made official stops
  becoming official; what was already made official stays official. Revoking
  write is forward-looking — the same honest limit as on the read path: it
  cannot recall what already happened.

## What must never happen

- A member changes a Space it was not given write to — reading the content, or
  holding its bytes, is not permission to change it.
- A writer hands write to another peer — a held grant never becomes the power
  to grant.
- A change joins the official history without the owner's side ordering it.
  _(derived — needs owner confirmation)_
- Two versions of a file silently overwrite each other — a collision always
  leaves a recorded copy. _(derived — needs owner confirmation)_
- A revocation edits what already became official — the recorded history is
  not rewritten.

## What this area does not decide

Each of these is a door left open, with the constraint that holds even while
it stays open:

- **What a recorded collision means next.** The recorded copy is guaranteed;
  the policy for resolving it — who is told, who picks, what the user sees —
  is not decided here.
- **Writers settling changes among themselves.** More than one writer changing
  a Space and converging without the owner's ordering is not designed. The
  standing constraint: one Space, one line of history.
- **Writing while the owner's side stays away.** Today such writes wait.
  Whether a Space should ever accept change with no owner contact at all is a
  kept question, not an answer.
- **Passing a piece of a grant onward.** Handing any part of a held right to
  another peer is off the read path by design, and the question is expected to
  return here. Whatever form the answer takes, one rule does not move: a
  holder can never create authority beyond what it holds.
- **A Space growing beyond its first pick.** A Space may later hold more than
  the pick it was born from, and nothing in this file forbids it. The settled
  part: the boundary stays about content — one history, one secret, one purge —
  so growth can never become a way to show different members different things.
- **More than one person owning a Space.** Co-ownership is not designed and
  not forbidden; nothing in the write area closes it either way.

---

_The detail layer points here, not the other way round: the write rule set,
and the enforced gates that land with it, trace back to the statements above.
`README.md` names the documents that hold them._
