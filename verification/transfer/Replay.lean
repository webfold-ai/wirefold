import Refinement

/- Decoded operations only. The byte parser, I/O and digest implementation are
   outside this model. The checks below are on the Aeneas-generated guard. -/
open Aeneas Aeneas.Std Result
namespace Transfer.Refinement
abbrev Bytes := List UInt8

inductive Command where
  | literal (data : Bytes)
  | copy (addr len : Usize)

def address (pos : Nat) (addr : Usize) : Nat :=
  if addr.val = 0 then pos else addr.val - 1

-- Independent reference, indexing an aligned copy at the old cursor.
def render (base : Bytes) (pos : Nat) : List Command → Bytes
  | [] => []
  | .literal data :: tail => data ++ render base (pos + data.length) tail
  | .copy addr len :: tail =>
    ((base.drop (address pos addr)).take len.val) ++ render base (pos + len.val) tail

-- The interpreter tests the output extent before calculating a source address.
-- Only a cursor exactly at the advertised size can close a successful trace.
inductive Replay (base : Bytes) (size : Usize) : Usize → List Command → Bytes → Prop where
  | done : Replay base size size [] []
  | literal {pos len finish : Usize} {data out tail} :
      transfer_kernel.extent.checked_extent pos len size = ok (some finish) →
      List.length data = len.val →
      Replay base size finish tail out →
      Replay base size pos (.literal data :: tail) (data ++ out)
  | copy {pos len finish src stop baseSize addr : Usize} {out tail} :
      transfer_kernel.extent.checked_extent pos len size = ok (some finish) →
      src.val = address (finish.val - len.val) addr →
      baseSize.val = base.length →
      transfer_kernel.extent.checked_extent src len baseSize = ok (some stop) →
      Replay base size finish tail out →
      Replay base size pos (.copy addr len :: tail)
        (((base.drop src.val).take len.val) ++ out)

theorem replay_exact {base size pos commands out} (h : Replay base size pos commands out) :
    out = render base pos.val commands ∧
    pos.val + out.length = size.val ∧ commands.length ≤ out.length := by
  induction h with
  | done => simp [render]
  | @literal pos len finish data out tail guard bytes _ ih =>
    obtain ⟨_, _, step⟩ := (accepted _ _ _ _).mp guard
    have positive := ((accepted _ _ _ _).mp guard).1
    obtain ⟨ref, sizeEq, count⟩ := ih
    constructor
    · simp only [render, bytes, ← step, ← ref]
    · simp only [List.length_append, List.length_cons]
      omega
  | @copy pos len finish src stop baseSize addr out tail dst whereFrom cap input _ ih =>
    obtain ⟨posLen, step, _, sourceEnd, fits, old⟩ :=
      (copy_exact _ _ _ _ _ _ _).mp ⟨dst, input⟩
    obtain ⟨ref, sizeEq, count⟩ := ih
    rw [old] at whereFrom
    constructor
    · simp only [render, ← step, ← ref, whereFrom]
    · simp only [List.length_append, List.length_take, List.length_drop, List.length_cons]
      omega

theorem verified_reconstruction {base size commands target output}
    (pack : Replay base size 0#usize commands target)
    (applyTrace : Replay base size 0#usize commands output) :
    output = target ∧ output.length = size.val ∧ commands.length ≤ size.val := by
  obtain ⟨a, len, count⟩ := replay_exact applyTrace
  have b := (replay_exact pack).1
  have zero : (0#usize).val = 0 := rfl
  rw [zero, Nat.zero_add] at len
  exact ⟨a.trans b.symm, len, len ▸ count⟩

#print axioms replay_exact
#print axioms verified_reconstruction
end Transfer.Refinement
