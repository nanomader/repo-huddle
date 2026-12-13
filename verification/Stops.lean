-- One chat, with successful admissions numbered by SQLite. Other chats may
-- consume numbers. Finishing or recovering a turn keeps its number retired.
structure Chat where
  latest : Nat := 0
  active : Bool := false
  cancelled : Bool := false
  deriving Repr

inductive Event where
  | ask (id : Nat)
  | stop (id : Nat)
  | finish

def accepts (c : Chat) (id : Nat) : Bool :=
  c.active && c.latest == id

def step (c : Chat) : Event → Chat
  | .ask id =>
      if !c.active && id > c.latest then ⟨id, true, false⟩ else c
  | .stop id => if accepts c id then { c with cancelled := true } else c
  | .finish => { c with active := false }

theorem onlyCurrent (c : Chat) (id : Nat) :
    accepts c id = true ↔ c.active = true ∧ c.latest = id := by
  simp [accepts]

-- Once acknowledged, no competing ask or stop can undo cancellation
-- before this turn finishes.
theorem staysCancelled (c : Chat) (id : Nat) (later : List Event)
    (ok : accepts c id = true) (pending : Event.finish ∉ later) :
    later.foldl step (step c (.stop id)) = { c with cancelled := true } := by
  have active := ((onlyCurrent c id).mp ok).1
  simp only [step, ok, if_true]
  induction later with
  | nil => rfl
  | cons e tail ih =>
    simp only [List.mem_cons, not_or] at pending
    have same : step { c with cancelled := true } e = { c with cancelled := true } := by
      cases e <;> simp_all [step]
    rw [List.foldl_cons, same]
    exact ih pending.2

theorem monotoneId (c : Chat) (e : Event) : c.latest ≤ (step c e).latest := by
  cases e <;> simp only [step] <;> try split
  all_goals simp_all <;> omega

theorem staysRetired (c : Chat) (old : Nat) (later : List Event)
    (retired : old < c.latest ∨ (old = c.latest ∧ c.active = false)) :
    let next := later.foldl step c
    accepts next old = false ∧ step next (.stop old) = next := by
  induction later generalizing c with
  | nil =>
    have no : accepts c old = false := by
      rcases retired with h | ⟨_, h⟩
      · simp [accepts, Nat.ne_of_gt h]
      · simp [accepts, h]
    simp [step, no]
  | cons e tail ih =>
    apply ih
    rcases retired with h | ⟨rfl, h⟩
    · exact .inl (Nat.lt_of_lt_of_le h (monotoneId c e))
    cases e <;> simp [step, accepts, h]
    split <;> simp_all

-- The Rust integration test drives these requests through the HTTP API.
def main : IO Unit := do
  let first := step {} (.ask 1)
  let ended := step (step first (.stop 1)) .finish
  let next := step ended (.ask 3)
  for (chat, id) in [(first, 2), (first, 1), (ended, 1), (next, 1), (next, 2), (next, 3)] do
    IO.println (accepts chat id)
