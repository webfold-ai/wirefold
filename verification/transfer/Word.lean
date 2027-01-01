import Init
import Extent

/- Finite-word semantics for the primitive subset used by checked_extent.
   This file is independent of Mathlib and the Aeneas interpreter.
   The outer Option distinguishes arithmetic failure from a rejected extent. -/
namespace Transfer.Word
abbrev W (cap : Nat) := Fin (cap + 1)
variable {cap : Nat}

def sub (a b : W cap) : Option (W cap) :=
  if b.val ≤ a.val then some ⟨a.val - b.val, by omega⟩ else none

def add (a b : W cap) : Option (W cap) :=
  if h : a.val + b.val ≤ cap then some ⟨a.val + b.val, by omega⟩ else none

-- Keep the same branch order as the Charon/Aeneas output.
def run (a b n : W cap) : Option (Option (W cap)) := do
  if b.val = 0 then some none
  else if a.val > n.val then some none
  else
    let remaining ← sub n a
    if b.val > remaining.val then some none
    else
      let finish ← add a b
      some (some finish)

theorem total (a b n : W cap) :
    (run a b n).map (Option.map Fin.val) =
      some (Transfer.checkedExtent a.val b.val n.val) := by
  by_cases hz : b.val = 0
  · simp [run, checkedExtent, hz]
  by_cases h : a.val > n.val
  · simp [run, checkedExtent, hz, h]
  have hle : a.val ≤ n.val := by omega
  by_cases large : b.val > n.val - a.val
  · simp [run, checkedExtent, sub, hz, h, hle, large]
  have fits : a.val + b.val ≤ cap := by omega
  simp [run, checkedExtent, sub, add, hz, h, hle, large, fits]

theorem machine (bits : Nat) (a b n : W (2^bits - 1)) :
    (run a b n).map (Option.map Fin.val) =
      some (Transfer.checkedExtent a.val b.val n.val) := total a b n

#print axioms total
#print axioms machine
end Transfer.Word
