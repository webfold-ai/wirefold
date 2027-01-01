import Extent

/- An effect-polymorphic guard. Unlike the Fin model the checked operations
   and the result monad are parameters, so this can be applied directly to
   the generated Rust definition without rewriting its control flow. -/
namespace Transfer.Guard
variable {W : Type} {R : Type → Type} [Monad R]
  [DecidableEq W] [LT W] [DecidableLT W]
  [HSub W W (R W)] [HAdd W W (R W)]

def run (zero a b n : W) : R (Option W) := do
  if b = zero then pure none
  else if a > n then pure none
  else
    let remaining ← n - a
    if b > remaining then pure none
    else
      let finish ← a + b
      pure (some finish)

theorem total [LawfulMonad R] (v : W → Nat) (zero : W)
    (hz : ∀ b, b = zero ↔ v b = 0)
    (hlt : ∀ a b, a < b ↔ v a < v b)
    (sub : ∀ n a, v a ≤ v n → ∃ r, n - a = (pure r : R W) ∧ v r = v n - v a)
    (add : ∀ a b n, v a + v b ≤ v n → ∃ r, a + b = (pure r : R W) ∧ v r = v a + v b)
    (a b n : W) :
    ∃ out, run (R := R) zero a b n = pure out ∧
      out.map v = checkedExtent (v a) (v b) (v n) := by
  by_cases z : b = zero
  · exact ⟨none, by simp [run, z], by simp [checkedExtent, (hz b).mp z]⟩
  have nz := mt (hz b).mpr z
  by_cases over : a > n
  · exact ⟨none, by simp [run, z, over], by simp [checkedExtent, (hlt n a).mp over]⟩
  have lo : ¬ v n < v a := mt (hlt n a).mpr over
  obtain ⟨r, hr, vr⟩ := sub n a (Nat.le_of_not_lt lo)
  by_cases large : b > r
  · have bad : v b > v n - v a := vr ▸ (hlt r b).mp large
    exact ⟨none, by simp [run, z, over, hr, large], by simp [checkedExtent, bad]⟩
  have good : ¬ v b > v n - v a := by rw [← vr]; exact mt (hlt r b).mpr large
  obtain ⟨e, he, ve⟩ := add a b n (by omega)
  exact ⟨some e, by simp [run, z, over, hr, large, he],
    by simp [checkedExtent, nz, show ¬ v a > v n from lo, good, ve]⟩

#print axioms total
end Transfer.Guard
