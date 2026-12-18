import { html, nothing } from "lit";
import type { schemas } from "../../apiClient";

export type Connection = schemas.TestConnectionResponse;

/** The outcome of a connection test, shown next to its button. */
export function renderConnection(result: Connection | null) {
  if (!result) return nothing;
  return result.error
    ? html`<span class="text-bad" role="status">${result.error}</span>`
    : html`<span class="text-ok" role="status"
        >Verbunden: ${result.entries} Einträge</span
      >`;
}
