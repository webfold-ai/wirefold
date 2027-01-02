---------------------- MODULE AuthenticatedDiff ----------------------
EXTENDS Naturals, FiniteSets
CONSTANTS A, B, C
Ids == {A,B,C}
Buckets == {{A,B},{C}}
VARIABLES local, remote, authorized, trusted, limit, phase, fetched, spent, observed
vars == <<local,remote,authorized,trusted,limit,phase,fetched,spent,observed>>
Plan == {b \in Buckets : local \cap b # remote \cap b /\ remote \cap b # {}}
Init == /\ local \in SUBSET Ids /\ remote \in SUBSET Ids
        /\ authorized \in BOOLEAN /\ trusted \in BOOLEAN
        /\ limit \in 0..2 /\ phase = "start" /\ fetched = {}
        /\ spent = 0 /\ observed = {}
Admit == /\ phase = "start"
         /\ phase' = IF authorized /\ trusted /\ Cardinality(Plan) <= limit THEN "fetch" ELSE "reject"
         /\ UNCHANGED <<local,remote,authorized,trusted,limit,fetched,spent,observed>>
Fetch == /\ phase = "fetch"
         /\ \E b \in Plan \ fetched :
              /\ spent' = spent+1
              /\ \/ /\ fetched' = fetched \cup {b}
                    /\ observed' = observed \cup (remote \cap b)
                    /\ phase' = phase
                 \/ /\ phase' = "reject"
                    /\ UNCHANGED <<fetched,observed>>
         /\ UNCHANGED <<local,remote,authorized,trusted,limit>>
Finish == /\ phase = "fetch" /\ fetched = Plan
          /\ phase' = "done"
          /\ observed' = observed \cup UNION {local \cap b : b \in {x \in Buckets : local \cap x = remote \cap x}}
          /\ UNCHANGED <<local,remote,authorized,trusted,limit,fetched,spent>>
Next == Admit \/ Fetch \/ Finish
Spec == Init /\ [][Next]_vars
Budget == spent <= limit
AuthorizedOutput == phase = "done" => authorized /\ trusted
ExactOutput == phase = "done" => /\ local \ observed = local \ remote
                                  /\ observed \ local = remote \ local
NoRepeatedFetch == fetched \subseteq Plan /\ Cardinality(fetched) <= spent
======================================================================
