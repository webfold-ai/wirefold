"""Independent finite-word check of the extent arithmetic, including wrap mutants."""
from transfer_guard import require_limits
require_limits()

import z3

for bits in (32, 64):
    a, b, limit = z3.BitVecs("a b limit", bits)
    add = z3.ZeroExt(1, a) + z3.ZeroExt(1, b)
    reference = z3.And(b != 0, z3.ULE(add, z3.ZeroExt(1, limit)))
    guard = z3.And(b != 0, z3.ULE(a, limit), z3.ULE(b, limit-a))
    wrapping = z3.And(b != 0, z3.ULE(a+b, limit))
    for name, test, expectation in (("production", guard, z3.unsat),
                                    ("wrap mutant", wrapping, z3.sat)):
        solver = z3.Solver()
        solver.add(test != reference)
        result = solver.check()
        print(bits, name, result)
        assert result == expectation
