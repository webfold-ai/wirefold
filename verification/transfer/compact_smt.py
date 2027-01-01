"""WFD2 integer and fallback model. Requires z3-solver. No cryptographic assumptions."""
from transfer_guard import require_limits
require_limits()

from z3 import And, BitVec, BitVecVal, Extract, If, LShR, Or, Solver, ULE, ULT, ZeroExt, sat, unsat


def check(name, condition, expected=unsat):
    solver = Solver()
    solver.add(condition)
    result = solver.check()
    print(name, result)
    if result != expected:
        raise RuntimeError((name, expected, result))


# bytes following a completed field are the next field, not padding.
def emit(n):
    digits = []
    for _ in range(4):
        more = ULE(128, n)
        digit = Extract(7, 0, n)
        digits.append(If(more, digit | 128, digit))
        n = LShR(n, 7)
    return digits


def accept(data, canonical=True):
    return And(*(ULE(128, x) for x in data[:-1]), ULT(data[-1], 128),
               data[-1] != 0 if canonical and len(data) > 1 else True)


def decode(data):
    value = BitVecVal(0, 32)
    for i, byte in enumerate(data):
        value |= ZeroExt(24, byte & 127) << (7 * i)
    return value


n = BitVec("value", 32)
raw = [BitVec(f"byte{i}", 8) for i in range(4)]
for k in range(1, 5):
    valid = And(ULE(0 if k == 1 else 1 << (7*(k-1)), n), ULT(n, 1 << (7*k)))
    encoded = emit(n)[:k]
    check(f"roundtrip {k}", And(valid, Or(~accept(encoded), decode(encoded) != n)))
    prefix = raw[:k]
    reconstructed = emit(decode(prefix))[:k]
    different = Or(*(a != b for a, b in zip(prefix, reconstructed)))
    check(f"unique {k}", And(accept(prefix), different))
    check(f"bound {k}", And(accept(prefix), ULE(1 << 28, decode(prefix))))
    if k > 1:
        check(f"overlong mutant {k}", And(accept(prefix, canonical=False), different), sat)

for bits in (32, 64):
    size = BitVec("target", bits)
    code = BitVec("candidate", bits)
    header = 5
    raw_size = size + header
    chosen = If(And(ULE(code, 2 << 20), ULT(code, raw_size)), code, raw_size)
    cap = ULE(size, 64 << 20)
    check(f"raw ceiling {bits}", And(cap, ULE(header, code),
          Or(ULT(chosen, header), ULT(raw_size, chosen), ULT(raw_size, size))))
    check(f"copy tag {bits}", And(cap, ULE(1 << 28, (size << 1) | 1)))
    check(f"fallback mutant {bits}", And(cap, ULE(code, 2 << 20), ULT(raw_size, code)), sat)
