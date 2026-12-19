import type { schemas } from "./apiClient";
import { actTypeLabels } from "./utils";

type ApplicationStatus = schemas.VideoApplicationSummary["status"];

type View = Pick<
  schemas.VideoApplicationView,
  "event_contacts" | "federation_representatives" | "act"
>;

/** Review status: value, German label, chip tone. */
export const STATUS: [ApplicationStatus, string, string][] = [
  ["pending", "In Prüfung", "warn"],
  ["confirmed", "Bestätigt", "ok"],
  ["denied", "Abgelehnt", "bad"],
];

/** Where an application's video download stands, for reviewers. */
export const DOWNLOAD: Record<string, string> = {
  queued: "Wartet auf den Download",
  downloading: "Wird heruntergeladen",
  ready: "Heruntergeladen",
  failed: "Download fehlgeschlagen",
  needs_password: "Passwort der Freigabe fehlt",
  disabled: "Download auf diesem Server nicht aktiviert",
  deleted: "Video gelöscht",
};

/**
 * The mail link for submissions the club sends itself: to the
 * Verbandsvertreter, copy to the event contacts, subject and text prefilled.
 * The video URL is named once the club has entered it.
 */
export const clubMailto = (view: View, videoUrl: string): string => {
  const { act } = view;
  const title = act.name || "Ohne Titel";
  const addresses = (people: { email: string }[]) =>
    people
      // The address stays readable; only what would break the link is encoded.
      .map(({ email }) => encodeURIComponent(email).replace("%40", "@"))
      .join(",");
  const url = videoUrl.trim();
  const body = [
    "Hallo,",
    "",
    "hiermit reiche ich den Antrag auf Videoqualifikation ein.",
    "",
    `Verein: ${act.clubs}`,
    `Kür: ${title}`,
    `Kürart: ${actTypeLabels[act.act_type]}`,
    `Fahrer/innen: ${act.riders.join(", ")}`,
    ...(url ? [`Video: ${url}`] : []),
    "",
    "[Bitte das ausgefüllte Antragsformular (PDF) anhängen und diese Zeile löschen.]",
    "",
    "Viele Grüße",
  ].join("\r\n");
  const fields = [
    ["cc", addresses(view.event_contacts)],
    ["subject", `Antrag auf Videoqualifikation: ${act.clubs} – ${title}`],
    ["body", body],
  ]
    .filter(([, value]) => value)
    .map(([key, value]) => `${key}=${encodeURIComponent(value)}`);
  return `mailto:${addresses(view.federation_representatives)}?${fields.join("&")}`;
};
