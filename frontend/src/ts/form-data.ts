/** A form field's text, trimmed; empty if it's missing. */
export const text = (data: FormData, name: string) => {
  const value = data.get(name);
  return typeof value === "string" ? value.trim() : "";
};
