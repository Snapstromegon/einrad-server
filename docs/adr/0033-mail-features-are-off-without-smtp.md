# Mail features are off without SMTP

SMTP is optional (ADR 0028, #472). Without it the server runs and every feature that needs a mail is switched off, instead of failing halfway or pretending to work.

**The API answers 503.** The endpoints that always send mail (`request_password_reset`, `resend_mail_validation`, `send_club_mail`) take the required `Mailer` extractor, so a request without SMTP is refused before the handler runs: `503` with `ServiceUnavailable` and "Der Mailversand ist nicht eingerichtet." Nothing is recorded (no reset token, no club mail). Settings that are set but unusable stay a generic 500 without the reason.

**The UI hides them.** It learns whether mails work from the public `get_smtp_configured` query: the password reset link, the Rundmail navigation entry and the "confirm your email" prompt are not shown. The query is loaded with the system status.

**Registration without SMTP skips the verification.** `register` takes `Option<Mailer>`; without one it creates the user, sends nothing, writes no verification token and stores the status `skipped`. Refusing to register would lock everyone out of a server that has no mail by choice; leaving the user `pending` would wait for a mail that never comes.

**The status is a three-state column.** `users.email_verified BOOLEAN` becomes `users.email_verification` with `CHECK (... IN ('pending', 'verified', 'skipped'))`. A boolean can't tell "not yet" from "never asked", and the difference matters once SMTP is set later: only `skipped` users may be offered the verification then (#552). The migration maps true to `verified` and false to `pending`; the down migration folds `skipped` into false. The API carries only the status (`email_verification` on the user, `contact_email_verification` on a club's contact), not a second boolean for the same fact. The users metric carries the status as its `status` label; the old `verified` label is gone, so dashboards must group by `status`.
