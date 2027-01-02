import Std

/- Independent composition of the command contract. The byte step includes
   the two integer reads, literal slicing or the source lookup. The premise
   linking that step to the implementation remains explicit. -/
namespace Transfer.Composition

abbrev Bytes := List UInt8
abbrev Step := Nat → Bytes → Option (Bytes × Bytes)

-- Input tail first, emitted bytes second. Only the initial position and
-- unconsumed input are carried from one iteration to the next.
def run (step : Step) (size : Nat) : Nat → Nat → Bytes → Option Bytes
  | _, pos, [] => if pos = size then some [] else none
  | 0, _, _ :: _ => none
  | n + 1, pos, b :: bs =>
      match step pos (b :: bs) with
      | none => none
      | some (tail, piece) =>
          (run step size n (pos + piece.length) tail).map (piece ++ ·)

inductive Trace (step : Step) (size : Nat) : Nat → Bytes → Bytes → Nat → Prop
  | done : Trace step size size [] [] 0
  | more {pos b bs tail piece out count} :
      step pos (b :: bs) = some (tail, piece) →
      Trace step size (pos + piece.length) tail out count →
      Trace step size pos (b :: bs) (piece ++ out) (count + 1)

variable {step : Step} {size pos fuel count : Nat} {input out : Bytes}

theorem complete (t : Trace step size pos input out count) :
    ∀ k : Nat, count ≤ k → run step size k pos input = some out := by
  induction t with
  | done => intro k _; cases k <;> simp [run]
  | more head _ ih =>
    intro k bound
    cases k with
    | zero => omega
    | succ n => simp [run, head, ih n (by omega)]

theorem sound (ok : run step size fuel pos input = some out) :
    ∃ k, Trace step size pos input out k ∧ k ≤ fuel := by
  induction fuel generalizing pos input out with
  | zero =>
    cases input with
    | nil =>
      by_cases h : pos = size
      · subst pos
        simp [run] at ok
        subst out
        exact ⟨0, .done, Nat.le_refl _⟩
      · simp [run, h] at ok
    | cons => simp [run] at ok
  | succ n ih =>
    cases input with
    | nil =>
      by_cases h : pos = size
      · subst pos
        simp [run] at ok
        subst out
        exact ⟨0, .done, Nat.zero_le _⟩
      · simp [run, h] at ok
    | cons b bs =>
      cases h : step pos (b :: bs) with
      | none => simp [run, h] at ok
      | some pair =>
        obtain ⟨tail, piece⟩ := pair
        cases r : run step size n (pos + piece.length) tail with
        | none => simp [run, h, r] at ok
        | some rest =>
          simp [run, h, r] at ok
          subst out
          obtain ⟨k, t, bound⟩ := ih r
          exact ⟨k + 1, .more h t, Nat.succ_le_succ bound⟩

theorem exact_stream (impl spec : Step)
    (same : ∀ atPos data, impl atPos data = spec atPos data) :
    run impl size fuel pos input = some out ↔
      ∃ k, Trace spec size pos input out k ∧ k ≤ fuel := by
  have eq : impl = spec := funext fun p => funext (same p)
  subst impl
  exact ⟨sound, fun ⟨_, t, le⟩ => complete t _ le⟩

theorem exact_length (t : Trace step size pos input out count) :
    pos + out.length = size := by
  induction t with
  | done => simp
  | more _ _ ih => simp only [List.length_append]; omega

-- Composition of an arbitrary number of equivalent block transitions.
-- This does not assume collision resistance or injectivity.
theorem chain {State Block : Type} (impl spec : State → Block → State)
    (one : ∀ s b, impl s b = spec s b) (initial : State) (blocks : List Block) :
    blocks.foldl impl initial = blocks.foldl spec initial := by
  induction blocks generalizing initial with
  | nil => rfl
  | cons b bs ih => simp only [List.foldl_cons, one, ih]

#print axioms exact_stream
#print axioms exact_length
#print axioms chain
end Transfer.Composition
