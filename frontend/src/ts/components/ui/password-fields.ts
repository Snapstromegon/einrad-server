import { html } from "lit";

/**
 * A new password and its repetition, as `password` and `passwordRepeat` of the
 * surrounding form. A template, not an element: the inputs have to be in the
 * form's own tree.
 */
export const passwordFields = () => html`<label>
    Passwort
    <input type="password" name="password" placeholder="Passwort" required />
  </label>
  <label>
    Passwort wiederholen
    <input
      type="password"
      name="passwordRepeat"
      placeholder="Passwort wiederholen"
      required
    />
  </label>`;
