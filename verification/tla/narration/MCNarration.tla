--------------------------- MODULE MCNarration ---------------------------
(* Bounds for TLC. ManyReqs: three requests for one key (the single-flight  *)
(* core). TwoKeys: two requests for hash h1 and one for h2 of the same     *)
(* slot (own key, the "written last" row). FourReqs: four requests for one *)
(* key, checked for safety under symmetry.                                 *)
EXTENDS Narration, TLC

CONSTANTS r1, r2, r3, r4, h1, h2

MCReqs == {r1, r2, r3}
MCHashes == {h1, h2}
ManyKeyOf == [r \in MCReqs |-> h1]
TwoKeyOf == [r \in MCReqs |-> IF r = r3 THEN h2 ELSE h1]

MCReqs4 == {r1, r2, r3, r4}
ManyKeyOf4 == [r \in MCReqs4 |-> h1]
Sym4 == Permutations(MCReqs4)
=============================================================================
