import CairnVerify

-- Each headline theorem, with the axioms it rests on. `check.sh` fails if any of
-- them uses `sorryAx` or an axiom of this project.
#print axioms Cairn.rebuild_eq_build
#print axioms Cairn.rebuild_after_changes
#print axioms Cairn.rebuild_unchanged_parses_nothing
#print axioms Cairn.rebuild_parses_only_new
#print axioms Cairn.Diff.mem_diff
#print axioms Cairn.Diff.mem_regrouped
#print axioms Cairn.Diff.regrouped_order_independent
#print axioms Cairn.Diff.regrouped_renumbered
#print axioms Cairn.Diff.diff_exact_of_renumbered
#print axioms Cairn.SystemIds.mergeStep_ids
#print axioms Cairn.SystemIds.commit_vouches
#print axioms Cairn.SystemIds.ids_location_independent
#print axioms Cairn.SystemIds.mem_mergeIds
#print axioms Cairn.SystemIds.ids_disjoint
