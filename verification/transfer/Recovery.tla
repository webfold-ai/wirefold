---------------------------- MODULE Recovery ----------------------------
EXTENDS Naturals, TLC
CONSTANT Mutant
VARIABLES phase, valid, prior, visible, durable, ack
vars == <<phase, valid, prior, visible, durable, ack>>
Init == /\ phase = "private"
        /\ valid \in BOOLEAN
        /\ prior \in {"absent", "other"}
        /\ visible = prior
        /\ durable = prior
        /\ ack = FALSE
Verify == /\ phase = "private"
          /\ phase' = IF valid THEN "verified" ELSE "failed"
          /\ UNCHANGED <<valid, prior, visible, durable, ack>>
FileSync == /\ phase = "verified"
            /\ phase' = "ready"
            /\ UNCHANGED <<valid, prior, visible, durable, ack>>
Link == /\ phase = "ready"
        /\ visible = "absent"
        /\ visible' = "ours"
        /\ phase' = "linked"
        /\ ack' = Mutant
        /\ UNCHANGED <<valid, prior, durable>>
DirSync == /\ phase = "linked"
           /\ durable' = visible
           /\ phase' = "done"
           /\ ack' = TRUE
           /\ UNCHANGED <<valid, prior, visible>>
Fail == /\ phase \in {"private","verified","ready","linked"}
        /\ phase' = "failed"
        /\ UNCHANGED <<valid, prior, visible, durable, ack>>
Crash == /\ phase # "recovered"
         /\ phase' = "recovered"
         /\ visible' \in {durable, visible}
         /\ UNCHANGED <<valid, prior, durable, ack>>
Stop == /\ phase \in {"done", "failed", "recovered"}
        /\ UNCHANGED vars
Next == Verify \/ FileSync \/ Link \/ DirSync \/ Fail \/ Crash \/ Stop
Spec == Init /\ [][Next]_vars
Safety == /\ (prior = "other" => visible = "other")
          /\ (visible = "ours" => valid)
          /\ (ack => visible = "ours")
=============================================================================
