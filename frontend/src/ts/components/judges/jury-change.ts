/**
 * Runs a jury command, then reloads the page's data. A failure is shown by the
 * page under `action` and resolves to `undefined`.
 */
export type JuryChange = <T>(
  run: () => Promise<T>,
  action: string,
) => Promise<T | undefined>;
