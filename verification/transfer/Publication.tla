---------------------------- MODULE Publication ----------------------------
EXTENDS Naturals, TLC
CONSTANT Mutant
W == {1, 2}
VARIABLES phase, valid, prior, owner, winners
vars == <<phase, valid, prior, owner, winners>>
Init == /\ phase = [i \in W |-> "start"]
        /\ valid \in [W -> BOOLEAN]
        /\ prior \in {0, 3}
        /\ owner = prior
        /\ winners = {}
Stage(i) == /\ phase[i] = "start"
            /\ phase' = [phase EXCEPT ![i] = IF valid[i] THEN "ready" ELSE "failed"]
            /\ UNCHANGED <<owner, winners, valid, prior>>
Link(i) == /\ phase[i] = "ready"
           /\ owner = 0 \/ Mutant
           /\ owner' = i
           /\ winners' = winners \cup {i}
           /\ phase' = [phase EXCEPT ![i] = "linked"]
           /\ UNCHANGED <<valid, prior>>
Fail(i) == /\ phase[i] \in {"start", "ready", "linked"}
           /\ phase' = [phase EXCEPT ![i] = IF @ = "linked" THEN "uncertain" ELSE "failed"]
           /\ UNCHANGED <<owner, winners, valid, prior>>
Ack(i) == /\ phase[i] = "linked"
          /\ phase' = [phase EXCEPT ![i] = "done"]
          /\ UNCHANGED <<owner, winners, valid, prior>>
Stop == /\ \A i \in W : phase[i] \in {"done", "failed", "uncertain"}
        /\ UNCHANGED vars
Next == (\E i \in W : Stage(i) \/ Link(i) \/ Fail(i) \/ Ack(i)) \/ Stop
Spec == Init /\ [][Next]_vars
Safety == /\ (prior = 3 => owner = 3)
          /\ (owner \in W => winners = {owner})
          /\ \A i \in W :
              /\ (i \in winners => valid[i] /\ owner = i)
              /\ (phase[i] \in {"linked", "done", "uncertain"} <=> i \in winners)
=============================================================================
