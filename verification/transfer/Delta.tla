------------------------------ MODULE Delta ------------------------------
EXTENDS Naturals, Sequences, TLC
CONSTANT N, Mutant
VARIABLES phase, checked, baseOK, layoutOK, targetOK, valid
vars == <<phase, checked, baseOK, layoutOK, targetOK, valid>>

Init == /\ phase = "initial"
        /\ checked = 0
        /\ baseOK \in BOOLEAN
        /\ layoutOK \in BOOLEAN
        /\ targetOK \in BOOLEAN
        /\ valid \in [1..N -> BOOLEAN]

Preflight == /\ phase = "initial"
             /\ phase' = IF baseOK /\ layoutOK THEN "reading" ELSE "failed"
             /\ UNCHANGED <<checked, baseOK, layoutOK, targetOK, valid>>
ReadChunk == /\ phase = "reading" /\ checked < N
             /\ IF valid[checked+1]
                   THEN /\ checked' = checked+1 /\ phase' = "reading"
                   ELSE /\ checked' = checked /\ phase' = "failed"
             /\ UNCHANGED <<baseOK, layoutOK, targetOK, valid>>
VerifyTarget == /\ phase = "reading" /\ checked = N
                /\ phase' = IF targetOK THEN "verified" ELSE "failed"
                /\ UNCHANGED <<checked, baseOK, layoutOK, targetOK, valid>>
Publish == /\ (phase = "verified" \/ (Mutant /\ phase = "reading"))
           /\ phase' = "published"
           /\ UNCHANGED <<checked, baseOK, layoutOK, targetOK, valid>>
Abort == /\ phase \in {"initial", "reading", "verified"}
         /\ phase' = "failed"
         /\ UNCHANGED <<checked, baseOK, layoutOK, targetOK, valid>>
Terminal == /\ phase \in {"failed","published"} /\ UNCHANGED vars
Next == Preflight \/ ReadChunk \/ VerifyTarget \/ Publish \/ Abort \/ Terminal
Spec == Init /\ [][Next]_vars

Safety == phase = "published" => baseOK /\ layoutOK /\ targetOK
                                   /\ checked = N /\ (\A i \in 1..N : valid[i])
=============================================================================
