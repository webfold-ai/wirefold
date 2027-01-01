------------------------------ MODULE Compact ------------------------------
EXTENDS Naturals, TLC
CONSTANT Mutant
VARIABLES size, code, mode, manifestOK, baseOK, targetOK, phase
vars == <<size, code, mode, manifestOK, baseOK, targetOK, phase>>
Raw == size + 5
Fits == code <= 8 /\ code < Raw
Init == /\ size \in 0..4
        /\ code \in 5..10
        /\ mode = "none"
        /\ phase = "new"
        /\ manifestOK \in BOOLEAN
        /\ baseOK \in BOOLEAN
        /\ targetOK \in BOOLEAN
Choose == /\ phase = "new"
          /\ mode' = IF Fits THEN "code" ELSE "raw"
          /\ phase' = "chosen"
          /\ UNCHANGED <<size, code, manifestOK, baseOK, targetOK>>
Authenticate == /\ phase = "chosen"
                /\ phase' = IF manifestOK /\ baseOK THEN "checked" ELSE "failed"
                /\ UNCHANGED <<size, code, mode, manifestOK, baseOK, targetOK>>
Apply == /\ phase = "checked"
         /\ phase' = IF targetOK \/ (Mutant /\ mode = "raw") THEN "published" ELSE "failed"
         /\ UNCHANGED <<size, code, mode, manifestOK, baseOK, targetOK>>
Stop == /\ phase \in {"failed","published"} /\ UNCHANGED vars
Next == Choose \/ Authenticate \/ Apply \/ Stop
Spec == Init /\ [][Next]_vars
Safety == /\ (mode = "code" => code <= 8 /\ code < size + 5)
          /\ (mode = "raw" => code > 8 \/ code >= size + 5)
          /\ (phase = "published" => manifestOK /\ baseOK /\ targetOK)
=============================================================================
