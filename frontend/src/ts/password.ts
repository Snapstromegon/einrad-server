const SPECIAL_CHARACTERS = `!"§$%&/()=?+-*#'_~.,:;<>|\\ {[]}`;

/** Why `password` is too weak for an account, or `null` if it is good. */
export const getProblemWithPassword = (password: string): string | null => {
  if (password.length < 8) {
    return "Passwort muss mindestens 8 Zeichen lang sein.";
  }

  const categories = [
    /[a-z]/.test(password),
    /[A-Z]/.test(password),
    /[0-9]/.test(password),
    SPECIAL_CHARACTERS.split("").some((char) => password.includes(char)),
  ].filter(Boolean).length;

  if (categories < 3) {
    return "Passwort muss mindestens 3 der folgenden Kategorien enthalten: Kleinbuchstaben, Großbuchstaben, Zahlen, Sonderzeichen.";
  }

  return null;
};
