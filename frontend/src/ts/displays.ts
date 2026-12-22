// Pairing of displays (#591). Pure helpers, so the unit tests can import them
// without a DOM.

/** Whether `value` is a complete pairing PIN. */
export const isPin = (value: string) => /^\d{6}$/.test(value);

/** What the board's QR code opens: "Anzeigen" with the PIN filled in. */
export const pairingUrl = (origin: string, pin: string) =>
  `${origin}/admin-displays?pin=${encodeURIComponent(pin)}`;
