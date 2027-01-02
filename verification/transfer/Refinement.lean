import Guard
import TransferKernel
open Aeneas Aeneas.Std Result
namespace Transfer.Refinement

private theorem diff_ok (n a : Usize) (h : a.val ≤ n.val) :
    ∃ r : Usize, n - a = (pure r : Result Usize) ∧ r.val = n.val - a.val := by
  have bound := UScalar.hBounds n
  refine ⟨⟨BitVec.ofNat _ (n.val - a.val)⟩, ?_, ?_⟩
  · change UScalar.sub n a = ok _
    unfold UScalar.sub
    rw [if_neg (Nat.not_lt.mpr h)]
  · change (n.val - a.val) % 2^UScalarTy.Usize.numBits = n.val - a.val
    exact Nat.mod_eq_of_lt (Nat.lt_of_le_of_lt (Nat.sub_le _ _) bound)

private theorem sum_ok (a b n : Usize) (h : a.val + b.val ≤ n.val) :
    ∃ r : Usize, a + b = (pure r : Result Usize) ∧ r.val = a.val + b.val := by
  have fits := Nat.lt_of_le_of_lt h (UScalar.hBounds n)
  refine ⟨UScalar.ofNatCore _ fits, ?_, rfl⟩
  change UScalar.tryMk .Usize (a.val + b.val) = ok _
  unfold UScalar.tryMk UScalar.tryMkOpt
  rw [dif_pos ((UScalar.check_bounds_eq_inBounds _ _).mpr fits)]
  rfl

theorem generated_total (a b n : Usize) :
    ∃ out : Option Usize, transfer_kernel.extent.checked_extent a b n = ok out ∧
      out.map UScalar.val = checkedExtent a.val b.val n.val := by
  have hz : ∀ x : Usize, x = 0#usize ↔ x.val = 0 := by
    intro x
    constructor
    · intro h; rw [h]; rfl
    · intro h; exact UScalar.eq_of_val_eq h
  have guard : transfer_kernel.extent.checked_extent a b n =
      Guard.run (R := Result) 0#usize a b n := by rfl
  rw [guard]
  exact Guard.total (R := Result) UScalar.val 0#usize hz
    (fun _ _ => Iff.rfl) diff_ok sum_ok a b n

-- Exact outcome, in both directions. No precondition on input values.
theorem generated_iff (a b n : Usize) (out : Option Usize) :
    transfer_kernel.extent.checked_extent a b n = ok out ↔
    out.map UScalar.val = checkedExtent a.val b.val n.val := by
  obtain ⟨result, hr, hv⟩ := generated_total a b n
  constructor
  · intro h
    have eq : result = out := Result.ok_injective (hr.symm.trans h)
    exact eq ▸ hv
  · intro h
    have eq := hv.trans h.symm
    have same : result = out := by
      cases result <;> cases out <;> simp only [Option.map, Option.some.injEq] at eq
      · rfl
      · contradiction
      · contradiction
      · exact congrArg some (UScalar.eq_of_val_eq eq)
    exact same ▸ hr

theorem rejected (a b n : Usize) :
    transfer_kernel.extent.checked_extent a b n = ok none ↔
      b.val = 0 ∨ a.val + b.val > n.val := by
  rw [generated_iff]
  change none = checkedExtent a.val b.val n.val ↔ _
  unfold checkedExtent
  have bad : (b.val = 0 ∨ a.val > n.val ∨ b.val > n.val - a.val) ↔
      b.val = 0 ∨ a.val + b.val > n.val := by omega
  split
  · rename_i h
    exact iff_of_true rfl (bad.mp h)
  · rename_i h
    exact iff_of_false (by intro eq; cases eq) (mt bad.mpr h)

theorem accepted (a b n e : Usize) :
    transfer_kernel.extent.checked_extent a b n = ok (some e) ↔
      a.val < e.val ∧ e.val ≤ n.val ∧ e.val = a.val + b.val := by
  rw [generated_iff, eq_comm]
  exact Transfer.exact _ _ _ _

-- Both independent extent checks performed for a WFD2 copy.
theorem copy_exact (at₀ src len size baseSize finish stop : Usize) :
    (transfer_kernel.extent.checked_extent at₀ len size = ok (some finish) ∧
     transfer_kernel.extent.checked_extent src len baseSize = ok (some stop)) ↔
    (0 < len.val ∧ finish.val = at₀.val + len.val ∧ finish.val ≤ size.val ∧
     stop.val = src.val + len.val ∧ stop.val ≤ baseSize.val ∧
     finish.val - len.val = at₀.val) := by
  rw [accepted, accepted]
  omega

#print axioms generated_total
#print axioms generated_iff
#print axioms rejected
#print axioms accepted
#print axioms copy_exact
end Transfer.Refinement
