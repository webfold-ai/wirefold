-------------------------- MODULE Inventory --------------------------
EXTENDS Naturals, FiniteSets
CONSTANT Ids
VARIABLES stored, current, pending, staged, version, base, authorized
vars == <<stored, current, pending, staged, version, base, authorized>>
Init == /\ stored = {{}}
        /\ current = {}
        /\ pending = {}
        /\ staged = FALSE
        /\ version = 0
        /\ base = 0
        /\ authorized = FALSE
Stage == /\ ~staged /\ version < 2
         /\ \E s \in SUBSET Ids : pending' = s
         /\ base' = version /\ staged' = TRUE
         /\ authorized' \in BOOLEAN
         /\ UNCHANGED <<stored,current,version>>
Persist == /\ staged /\ authorized
           /\ stored' = stored \cup {pending}
           /\ UNCHANGED <<current,pending,staged,version,base,authorized>>
Commit == /\ staged /\ authorized /\ base = version /\ pending \in stored
          /\ current' = pending /\ version' = version+1 /\ staged' = FALSE
          /\ UNCHANGED <<stored,pending,base,authorized>>
Concurrent == /\ version < 2 /\ \E s \in stored : current' = s
              /\ version' = version + 1
              /\ UNCHANGED <<stored,pending,staged,base,authorized>>
Crash == /\ staged /\ staged' = FALSE /\ UNCHANGED <<stored,current,pending,version,base,authorized>>
Next == Stage \/ Persist \/ Commit \/ Concurrent \/ Crash
Spec == Init /\ [][Next]_vars
Published == current \in stored
TypeOK == /\ stored \subseteq SUBSET Ids /\ current \subseteq Ids
          /\ pending \subseteq Ids /\ version \in 0..2
CommitGuard == [][ (version' = version+1 /\ staged /\ ~staged') => (authorized /\ base = version /\ pending \in stored)]_vars
=======================================================================
