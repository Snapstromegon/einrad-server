# Undo takes back only the last timeplan change, from two snapshots

The commands the timeline ("Zeitplan V2") changes the timeplan with save the rows of `timeplan` and `timeplan_slots` before and after, in their own transaction, in the one row of `timeplan_undo`. `undo_timeplan_change` writes the rows from before back, with their ids, only for the user who made the change and only while the timeplan is still as the change left it. The comparison includes the progress of acts and finalist slots, which undo never writes. Commands that don't record (the up and down moves of the table, combining and resetting blocks, reruns, the live steps) end the chance to undo by changing what is compared.

We rejected an undo stack or a history table: only the last change is wanted for now, and more comes with a later switch to event sourcing. We rejected inverse commands: each command would need its own, and a delete or a moved day's start can't be rebuilt from its parameters.
