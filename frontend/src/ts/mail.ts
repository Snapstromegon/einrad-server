import type { schemas } from "./apiClient";

export type EmailVerification = schemas.User["email_verification"];

/**
 * Whether the user is asked to confirm their email address: only while the
 * server can send the mail, and not for users who registered without SMTP.
 */
export const awaitsVerification = (
  status: EmailVerification,
  smtpConfigured: boolean | undefined,
) => status === "pending" && smtpConfigured === true;

/** The chip for a user's verification status in the user list. */
export const verificationChip = (status: EmailVerification) =>
  ({
    verified: { label: "verifiziert", tone: "ok" },
    pending: { label: "unverifiziert", tone: "warn" },
    skipped: { label: "nicht geprüft", tone: "" },
  })[status];
