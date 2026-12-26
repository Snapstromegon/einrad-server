import { css } from "lit";

/**
 * A seat of a jury: the tab with its label (T1), then the judge's name and
 * club in `.pick`. `data-state` is filled, free or off (no such seat);
 * `.letter` heads a row of them. Used by the Juryplan's seat table and the
 * merge of Durchgänge. After `adminStyles`.
 */
export const jurySeatStyles = css`
  .letter {
    display: flex;
    align-items: center;
    justify-content: center;
    font-weight: 700;
    color: var(--color-text-muted);
  }

  .letter .full {
    display: none;
  }

  .seat {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    min-width: 0;
    border: 1px solid var(--color-border);
    border-radius: 0.4rem;
    background: var(--color-surface);
  }

  .seat[data-state="free"] {
    border-style: dashed;
  }

  .seat[data-state="off"] {
    border-style: none;
    background: var(--color-surface-2);
    opacity: 0.5;
  }

  .seat.extra {
    border-color: var(--color-warning-border);
  }

  .seat.reserve {
    border-style: dashed;
    border-color: var(--color-primary-strong);
  }

  .seat.reserve .tab {
    background: var(--color-primary-soft);
    color: var(--color-primary-strong);
    font-size: 11px;
    white-space: nowrap;
  }

  .tab {
    display: flex;
    align-items: center;
    justify-content: center;
    flex: none;
    min-width: 1.9rem;
    padding: 0 0.3rem;
    border: 0;
    border-radius: 0.35rem 0 0 0.35rem;
    background: var(--color-primary-strong);
    color: var(--color-on-primary-strong);
    font: inherit;
    font-size: 12px;
    font-weight: 700;
  }

  .seat[data-state="free"] .tab {
    background: var(--color-surface-2);
    color: var(--color-text-muted);
    border-right: 1px dashed var(--color-border);
  }

  .seat .pick {
    flex: 1;
    min-width: 0;
    padding: 0.4rem 0.5rem;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }

  .name,
  .club {
    display: block;
    overflow-wrap: anywhere;
  }

  .club {
    color: var(--color-text-muted);
    font-size: 12px;
  }

  @media (max-width: 720px) {
    .letter {
      display: block;
      margin: 0.6rem 0 0.25rem;
      font-size: 12px;
    }

    .letter .l {
      display: none;
    }

    .letter .full {
      display: inline;
    }

    .seat {
      flex-wrap: wrap;
      margin-bottom: 0.4rem;
    }

    .seat[data-state="off"] {
      display: none;
    }
  }
`;
