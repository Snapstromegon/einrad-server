import { css } from "lit";

/**
 * `[data-d="female"]` and so on set `--c` (the discipline's colour), its
 * light and medium tints and the warm-up's hatching.
 */
export const disciplineStyles = css`
  [data-d],
  :host {
    --c: var(--color-discipline-none);
    --tint: var(--color-discipline-none-soft);
    --mid: var(--color-discipline-none-border);
  }

  [data-d="male"],
  :host([data-d="male"]) {
    --c: var(--color-discipline-male);
    --tint: var(--color-discipline-male-soft);
    --mid: var(--color-discipline-male-border);
  }

  [data-d="female"],
  :host([data-d="female"]) {
    --c: var(--color-discipline-female);
    --tint: var(--color-discipline-female-soft);
    --mid: var(--color-discipline-female-border);
  }

  [data-d="pair"],
  :host([data-d="pair"]) {
    --c: var(--color-discipline-pair);
    --tint: var(--color-discipline-pair-soft);
    --mid: var(--color-discipline-pair-border);
  }

  [data-d="group"],
  :host([data-d="group"]) {
    --c: var(--color-discipline-group);
    --tint: var(--color-discipline-group-soft);
    --mid: var(--color-discipline-group-border);
  }

  [data-d],
  :host {
    --hatch: repeating-linear-gradient(
      135deg,
      var(--mid) 0 3px,
      transparent 3px 7px
    );
  }
`;
