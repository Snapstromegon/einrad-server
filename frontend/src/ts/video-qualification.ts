import type { schemas } from "./apiClient";

type Mode = schemas.VideoQualificationSettings["settings"]["mode"];

/**
 * What a video-qualification mode uses, after #412's capability matrix: each
 * mode adds to the one before. The admin settings show only these inputs.
 */
export const videoModeUses = (mode: Mode) => ({
  /** Form source, instructions, public contacts, act types and deadline. */
  form: mode !== "off",
  eventMail: mode !== "off" && mode !== "link_to_form",
  downloads: mode === "on" || mode === "on_without_rep_mail",
  representativeMail: mode === "on",
});
