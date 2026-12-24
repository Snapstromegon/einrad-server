import { css } from "lit";

/**
 * The forms of the account pages (login, registration, password, new club),
 * inside `cup-centered-icon-box`. `#login` is the link back to the login.
 */
export const authStyles = css`
  form {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    background: var(--color-surface);
    padding: 2rem;
    border-radius: 0.5rem;

    & input,
    button,
    a {
      padding: 0.5rem;
    }

    & button,
    a {
      background: var(--color-secondary-strong);
      color: var(--color-on-secondary-strong);
      border: none;
      border-radius: 0.5rem;
      cursor: pointer;
    }

    & #login {
      background: var(--color-surface);
      color: var(--color-primary-strong);
    }
  }

  #action-buttons {
    display: flex;
    gap: 1rem;
    flex-wrap: wrap;

    & button,
    & a {
      flex-grow: 1;
      display: flex;
      align-items: center;
      gap: 0.5rem;
      padding-right: 1rem;
    }

    & a {
      text-decoration: none;
    }
  }

  label {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  #error {
    border: 0.1rem solid var(--color-error);
    color: var(--color-error-strong);
    padding: 0.5rem;
    border-radius: 0.5rem;
  }
`;
