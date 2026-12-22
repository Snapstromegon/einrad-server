# A rerun resets the start and keeps a history

An interrupted act has to run again. The live timeplan knows one start per act (and per finalist slot), and everything that reads it (Weiter, Zurück, the prediction, the startlist, the boards, the player, the jury plan) handles a planned start already.

**A rerun puts the start back to planned.** The times of the interrupted run move to `act_reruns`, one row per rerun, from which `cancel_rerun` restores them. The start goes behind the started slots of the running block (or its reopened or the next one), and that block's order is stored, as loading sorts started slots first but keeps the planned order.

**Alternative.** A second timeplan slot for the same act would keep the interrupted run visible as done. It needs act times per slot instead of per act, a check of every query by act id, and two starts of one act in the block order and in the frontend.

**Consequences.** Lists show the act once, at its new time; the lost run shows as delay. A start with a history row still counts as started where that protects it (its final's slot, skipping or restoring a Vorlauf).
