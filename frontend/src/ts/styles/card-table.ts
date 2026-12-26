import { css } from "lit";

/**
 * A `table.dense.cards` on phones: one card per row, each cell labelled by its
 * `data-label`; `td.head` is the card's title. After `adminStyles`.
 */
export const cardTableStyles = css`
  /* The seat table's breakpoint. */
  @media (max-width: 720px) {
    table.cards,
    table.cards tbody,
    table.cards tr,
    table.cards td {
      display: block;
    }

    table.cards.fit {
      width: 100%;
    }

    /* The header row stays for screen readers only. */
    table.cards thead {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }

    table.cards tbody tr {
      margin-bottom: 0.5rem;
      padding: 0.25rem 0.5rem;
      border: 1px solid var(--color-border);
      border-radius: 0.5rem;
      background: var(--color-surface);
    }

    table.dense.cards tbody tr > td {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 0.25rem 0.75rem;
      min-width: 0;
      border-bottom: 1px solid var(--color-border);
      background: transparent;
      white-space: normal;
      overflow-wrap: anywhere;
    }

    table.dense.cards tbody tr > td:last-child {
      border-bottom: 0;
    }

    table.cards td[data-label]::before {
      content: attr(data-label);
      flex: none;
      color: var(--color-text-muted);
      font-weight: 600;
    }

    table.dense.cards tbody tr > td.head {
      display: block;
      font-size: 1.1em;
    }

    table.dense.cards tbody tr > td.actions {
      width: auto;
      justify-content: flex-end;
    }

    table.cards .chips {
      display: flex;
      max-width: 100%;
      min-width: 0;
    }

    table.cards .chip {
      max-width: 100%;
      white-space: normal;
      border-radius: 0.75em;
    }

    table.cards select {
      max-width: 100%;
    }

    table.dense.cards tbody tr > td.empty {
      display: block;
    }

    table.cards td input[type="number"] {
      width: 4.5em;
      min-width: 0;
    }
  }
`;
