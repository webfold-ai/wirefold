#!/usr/bin/env bash
set -euo pipefail
if grep -Eq 'sorryAx|declaration uses .sorry.' "$1"; then exit 1; fi
for lemma in generated_total generated_iff rejected accepted copy_exact replay_exact verified_reconstruction; do
    grep -Fq "'Transfer.Refinement.$lemma' depends on axioms: [propext, Classical.choice, Quot.sound]" "$1"
done
