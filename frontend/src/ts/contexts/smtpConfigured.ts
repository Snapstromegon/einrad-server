import { createContext } from "@lit/context";

/** Whether the server can send mails; `null` until known. */
export const smtpConfiguredContext = createContext<boolean | null>(
  Symbol("smtp_configured"),
);
