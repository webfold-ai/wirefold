import Init

/- Mathematical model only. Charon/Aeneas generate a separate TransferKernel.lean. -/
namespace Transfer
def checkedExtent (offset length limit : Nat) : Option Nat :=
  if length = 0 ∨ offset > limit ∨ length > limit - offset then none
  else some (offset + length)

theorem exact (a b limit e : Nat) :
    checkedExtent a b limit = some e ↔ a < e ∧ e ≤ limit ∧ e = a + b := by
  unfold checkedExtent
  split <;> simp <;> omega

theorem boundedMachineAdd (a b limit e maxWord : Nat)
    (hm : limit ≤ maxWord) (h : checkedExtent a b limit = some e) :
    a ≤ limit ∧ b ≤ limit - a ∧ a + b ≤ maxWord := by
  rw [exact] at h
  omega

theorem adjacent (a b c limit mid finish : Nat)
    (h₁ : checkedExtent a b limit = some mid)
    (h₂ : checkedExtent mid c limit = some finish) :
    a < mid ∧ mid < finish ∧ checkedExtent a (b + c) limit = some finish := by
  rw [exact] at h₁ h₂
  rw [exact]
  omega

#print axioms exact
#print axioms boundedMachineAdd
#print axioms adjacent
end Transfer
