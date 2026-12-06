# Video qualification applications: one per act, a history, mails after the commit

The club side of #412 (#416) builds on the settings of ADR 0030.

**One application per act.** `video_applications` has `UNIQUE(act_id)`. `video_application_history` keeps every submission, share password update and decision with the status after it; the application row keeps the first `submitted_at`, which a later password update mail names. The completed PDF is a file `<uuid>.pdf` in the data folder `video_applications` (ADR 0026), served only by an authenticated endpoint to clubs with access to the act and to admins. The share password is stored in clear text for now and is write-only (ADR 0030): never in an API response, a log, a club-visible view or a mail to a club contact.

**The mode is read at every request.** `off` rejects new club saves (admins still review); `link_to_form` stores the URL and password and shows the form, with no status, PDF, history or mail; `link_tracking`, `on` and `on_without_rep_mail` add the status, the PDF and the mails. A changed URL or PDF resets the decision to `pending` and drops a password of the old URL; a password alone only adds a history entry and an update mail; an unchanged save does nothing. The deadline closes all club saves; the review stays open. A mode downgrade deletes nothing.

**Who gets which mail.** The event contacts get every submission mail and update mail; the representatives only in `on`; each recipient gets a message of its own. The PDF goes with the submission mail to every recipient of it. The submitting user gets a receipt and, in the tracking modes, a mail for a later `confirmed` or `denied` decision, at their verified address only and never with the PDF or a password. A password is mailed only when the club supplied it; event-configured share passwords and WebDAV credentials never are.

**The server decides who may give a password.** A pure function classifies the URL against the profiles and share roots: only a Nextcloud public share (`/s/<token>`, also `/index.php/s/<token>`) without a matching share root asks for a password. The hint endpoint answers just that boolean, never which entry matched (tokens are secret); a password sent for any other URL is dropped.

**Mails are sent after the commit, and a failing mail doesn't fail the save.** The application is saved either way; the failure is logged.
