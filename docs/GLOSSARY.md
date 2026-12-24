# Unicycle freestyle competition registration

The registration and event-day tool for one unicycle freestyle competition (here the Landesmeisterschaft NRW / NI / HB): clubs register their riders, acts and judges; the organizer plans the timeplan and the jury and runs the event day. Terms are English; the German word clubs and the Ausschreibung use is in brackets.

## Language

### The event

**Competition** (Wettkampf):
The one event this tool runs, with its dates, deadlines, fees and rules.
_Avoid_: Event, Cup, Meisterschaft (as a term in the tool)

**Competition file**:
The file that imports a competition with its categories, heats, finals and timeplan; applied only when the database has no competition yet, or on purpose as a replace (`--replace-competition` or the import in the admin UI). The database stays the source of the competition (ADR 0005).
_Avoid_: Config (for the competition)

**Branding**:
The competition's logo and colors on every page; without its own, the competition shows the default built into the server, and a replace keeps it unless the competition file sets it (ADR 0009).
_Avoid_: Theme, design (for the logo and colors)

**Feature** (Funktion):
A part of the tool that is still being refined and that the competition turns on, off or leaves unset (`[competition.features]`, or "Funktionen" in the admin UI); unset follows the default built into the server. Not part of the system config.
_Avoid_: Feature flag, setting (for this)

**Break image** (Pausenbild):
The image the info board shows while no act runs. Without its own, the logo applies, and without that the break image built into the server.

**Sponsor**:
An entry of the ordered list whose logos fill the info board's footer: an image, a name (alt text) and an optional link. Without sponsors there is no footer; the logos of the NRW cup are presets to add.
_Avoid_: Partner, sponsor logo (for the entry)

**Image source**:
Where the logo, break image or a sponsor's logo comes from: an inline SVG, an upload, or a URL the server downloads at startup and on "Bilder aktualisieren". The server serves its local copy and keeps the last good one if a download fails (ADR 0010).

**ID**:
The identity of an entity (a category, heat, final, club, rider, act and so on): a UUIDv7 the server assigns when it is created, which never changes and which everything else refers to. It is not shown to people and not written in competition files (ADR 0018).
_Avoid_: Key, number (for the identity)

**Name**:
The text people read for an entity, e.g. a category's or a heat's. It is editable, unique where the domain needs it, and never what other things refer to; renaming changes nothing else (ADR 0017, ADR 0018).
_Avoid_: ID, key (for the name)

**Code**:
The short, editable form of a heat's or final's name, e.g. "E EM 1", for tight spaces and for references in competition files. Like a name, it is not the entity's identity (ADR 0017, ADR 0018).
_Avoid_: ID, key (for the code)

**System config**:
The settings of the server itself (address, database, SMTP, secrets), from the config file, environment variables and CLI flags, plus the **system settings** kept in the database (the JWT secret and optional SMTP settings; a configured SMTP replaces the stored one at startup, and mails only read the stored one); separate from the competition, which lives in the database.
_Avoid_: Config (for the competition), settings (for the competition's)

**System settings**:
The part of the system config that lives in the database's single-row `system_settings` table instead of the config file (ADR 0028), one typed column per setting; the JWT secret is the first. A new setting needs a migration adding the column and a typed field in the server. A value set by CLI, environment or config file updates the stored one, and the first-run setup writes what it generates there. Not the competition's settings.
_Avoid_: Competition settings, config file

**First-run setup** (Ersteinrichtung):
The guided steps a server shows instead of refusing to start, when no database is configured, its system config is incomplete or there is no System admin yet: it first asks for the database path and writes `DATABASE_URL` to `.env` if none is configured, then it saves the system config (and generates the JWT secret into the system settings) and creates the first System admin, then hands over to setup mode (ADR 0011, ADR 0028).
_Avoid_: Onboarding, installer, setup mode (for this)

**Setup token**:
The one-time secret that unlocks first-run setup, made new on every start and valid until the first-run setup is done; whoever can read the server's log or its working directory has it. If `SETUP_TOKEN` is set, that value is the token instead, and it is neither logged nor written to the token file.
_Avoid_: Setup password, invite code

**Setup mode**:
The server running without a competition, until a System admin imports a competition file or creates a competition from scratch in the admin UI (only a System admin creates or imports the first one; a replace is the Organizer's); everyone else sees "noch nicht eröffnet".

**Unmapped list**:
The judge registrations whose jury unit has no namesake heat or final any more, shown in the admin judges view ("Jury") for the jury lead to register for a heat's Vorlauf or a final, or to drop. A competition replace puts the registrations it drops there, and the migration to jury units (ADR 0016) those it could not map.

**Determining day** (Stichtag):
The day ages are counted on for categories: 1 June of the season, for every act type.
_Avoid_: Age day, reference date

**Registration** (Anmeldung):
The period from Meldestart to Meldeschluss in which clubs register riders, acts and judges themselves.
_Avoid_: Sign-up, Meldung

**Meldeschluss**:
The end of the registration; afterwards only the organizer changes registrations.
_Avoid_: Deadline (without saying which)

**Judge registration deadline** (Ende der Jury-Anmeldung):
The end of the judge registration; the Meldeschluss unless the competition sets its own.

**Music upload deadline** (Musik-Upload bis):
The last day clubs can upload their acts' music.

**Organizer** (Veranstalter, Ausrichter):
Whoever runs the competition, here the host club; acts in the tool through its organizer team and the **Organizer role**.
_Avoid_: Admin (for the organizer itself), host

**Jury lead** (Juryleitung):
The team that plans the jury, leads it at the event and decides objections.
_Avoid_: Chief judge, Oberschiedsrichter

### Access

**Role** (Rolle):
A fixed set of things a user may do on the organizer side, granted to a user; a user can hold several.
_Avoid_: Permission (for the set), Recht

**Organizer role** (Veranstalter):
The role of the host club's team (the role, not the host club itself, which is the **Organizer**): everything about the competition, including granting roles other than System admin, but nothing that is only for the system (creating or importing the first competition, backups, reloading the database, the system view).
_Avoid_: Admin, Orga-Leitung

**System admin** (Systemadmin):
The role of whoever operates the server: everything, including what only the system admin may do. The `[admin]`/`ADMIN` seed, the first-run setup and a database restore create one; only a System admin grants or takes the role (in the users table of the system view, not the event's), and the last one stays (ADR 0031).
_Avoid_: Superuser, Admin

**Support**:
The role for people who help clubs: it acts for any club like the Organizer role does (also after the Meldeschluss) and sees the clubs, contacts and riders with their birthdates, but has no access to payments, users, planning or backups.
_Avoid_: Helpdesk, Club admin

**Organizer team** (Orga-Team):
Every user holding at least one role.
_Avoid_: Staff, Helfer (as a term in the tool)

**Fotograf** (Fotograf, Fotografin):
The organizer role for the person taking photos at the event: sees the internal timeplan, the acts and the live act, and links Kürfotos to acts.
_Avoid_: Photographer (as a role name)

**Email verification** (E-Mail-Bestätigung):
Where a user's email address stands: _pending_ (a verification mail was sent and its link is not followed yet), _verified_, or _skipped_ (the user registered while no SMTP was set, so no mail could be sent). Skipped is not unverified: nothing is waiting, and no prompt asks for it (ADR 0033).
_Avoid_: Email confirmed, activated

### Clubs and riders

**Club** (Verein):
A club that registers riders, acts and judges and pays for them.
_Avoid_: Team, Verband

**Club contact** (VereinsansprechpartnerIn, Kontaktperson):
The person whose account registered the club and manages its registration.
_Avoid_: Owner, Trainer

**Club representative** (Vereinsverantwortliche/r):
The person who files objections for the club; the club contact unless the club names someone else.
_Avoid_: Contact, Verantwortlicher (without "Vereins-")

**Club code** (Vereinscode):
A short code identifying the club in bank transfer references, unchanged when the club is renamed.

**Club mail** (Rundmail):
A mail the organizer team writes once and sends to selected clubs, each club getting its own copy with its own data, addressed to its club contact and club representative.
_Avoid_: Newsletter, Massenmail, Serienbrief

**Video qualification** (Videoqualifikation):
The application of a club's act to qualify with a video instead of a competition result. Each competition switches it on or off (default off) and chooses a **Submission** (how clubs hand it in) and whether clubs track their application (**Club tracking**); switching it off never deletes applications or media. While it is on, the club sees an application form from a chosen **Form source** (bundled PDF, the federation's URL, a custom URL or an uploaded PDF); nothing falls back to another source. The organizer also sets instructions, the event's contacts (while there are none, the event's own contact address stands in) and the **Federation representatives**, own ones and **Representative groups**, eligible act types and a deadline. The video is fetched from a **Nextcloud profile** (a named read-only WebDAV account) or a **Share root** (a public share with its password, optionally mapped to a profile's folder), kept by the system admins for all events or by the event itself; whether the server downloads videos at all is a system setting. The passwords are write-only. (ADR 0030)
_Avoid_: Video application (for the setting)

**Submission** (Einreichung):
How clubs hand in a video qualification: `club_mail` (the club enters the video URL and sends the application mail itself), `upload_club_mail` (it also uploads the completed PDF, still sending the mail itself) or `upload_auto_mail` (the app mails the application to the **Federation representatives** and the event contacts). Where the club sends the mail, the app prepares a mail link for it.

**Club tracking** (Verfolgung für Vereine):
Whether clubs see the status and history of their **Video qualification application** and get a mail on a decision. Admins record decisions either way.

**Federation representative** (Verbandsvertreter/in):
One of the people of a federation who decide on video qualifications, with a label such as the federation they belong to; clubs see their names and addresses, and the workflow mails them.
_Avoid_: State representative, Landesvertreter, Representative (alone), Club representative. Not a club's representative (the person responsible for a club, see ADR 0007).

**Representative group** (Vertretergruppe):
A named set of **Federation representatives** kept by the system admins for all events, e.g. "Deutschland"; a person can be in several. An event's video qualification uses groups as they stand.
_Avoid_: Vertreterliste
**Video qualification application** (Antrag auf Videoqualifikation):
A club's application for one act, at most one per act: the video URL, an optional **Share password** the club supplied, in the upload submissions an optional completed PDF, a status `pending`, `confirmed` or `denied` with an optional public note, and a history. The **Federation representatives** record the decision outside the system; an organizer enters it. Changing the URL or the PDF before the deadline resets it to `pending`; a new share password alone doesn't. (ADR 0031)
_Avoid_: Video qualification (for one act's application)

**Video download** (Video-Download):
The server's private copy of an application's video, made by a background worker while the system setting `video_downloads` is on (off by default) and the event's **Video qualification** is enabled, whatever its **Submission**. Its state is `queued`, `downloading`, `ready`, `failed`, `needs_password`, `deleted` or `disabled` (downloads off; the URL is kept). Changing the URL, whether by the club or corrected by an admin, drops the copy and downloads again. Limited to a size per video (default 10 GiB) and optionally a total storage cap, both system settings; never transcoded; served only to the Musiksteuerung and admins. An admin can retry it, and can delete the downloaded video and the uploaded PDF independently: the file goes, the link, the decision and the history stay, and a deleted video is fetched again only by a retry. (ADR 0035)
_Avoid_: Upload (the club doesn't upload the video), Cache (it is not rebuilt automatically)

**Share password**:
The password of a public Nextcloud share, supplied by the club for one application. Asked only for a Nextcloud public share without a **Share root** (system or event). Stored in clear text for now, write-only, mailed only to the event contacts and the **Federation representatives**, and only where the app sends the application mail (**Submission** `upload_auto_mail`). (ADR 0031)

**Rider** (FahrerIn):
A person of a club who rides in acts.
_Avoid_: Starter, StarterIn, TeilnehmerIn, athlete

### Acts

**Act** (Kür):
One performance with music: a single, a pair, a small group or a large group.
_Avoid_: Routine, performance, Start

**Act format** (Kürformat):
How an act is performed: `live` (rides on the floor to its uploaded song, the default) or `video` (a video is played back instead; no song is missing). Not the act type (single, pair, group). A confirmed **Video qualification application** sets the format to `video` and moves the act behind the other acts of its category; a rejection sets it back to `live` and keeps the position. Organizers can switch it by hand. Shuffling keeps video acts behind the live acts. (#590)
_Avoid_: Act type (for this meaning)

**Hall video** (Saalvideo):
The video of the running video act as the music control plays it, always muted; the info boards mirror it. Its playback (playing or paused, and where) is in the database until the act ends. Only the downloaded copy is played. A competition can switch it off (`hall_video`). (#413)

**Music length** (Musiklänge):
How long an act's uploaded song plays, measured from the original file. Unknown while it is measured and for an invalid file.

**Single** (Einzelkür):
An act of one rider, ranked separately for women and men (Einzel weiblich / Einzel männlich).

**Pair** (Paarkür):
An act of two riders; its age is the older rider's. Pairs across clubs are linked by the organizer.

**Pair request** (Paaranfrage):
A rider's wish to ride a pair with a named partner who isn't linked yet; within a club it's linked once the partner is registered, across clubs the organizer confirms it. It pays a start but doesn't count towards the jury obligation until it's a pair.
_Avoid_: Unconfirmed pair, Partnerwunsch

**Small group** (Kleingruppe):
A group act of up to 8 regular riders; the club chooses the type, the size only warns.

**Large group** (Großgruppe):
A group act of 9 or more regular riders.

**Regular rider** (FahrerIn einer Gruppe):
A rider who performs in a group; groups need at least 3.

**Replacement rider** (Ersatzfahrer/in):
A rider who stands in for a group if needed; counts for the group's age and pays a start, but gets no medal and doesn't count towards its size.
_Avoid_: Substitute, Reserve

**Owner club** (Verein der Gruppe):
The club that created a group act; riders of other clubs can join it, and it counts for the owner club's jury obligation.

**Incomplete group** (unvollständige Gruppe):
A group with fewer than 3 regular riders; it stays registered but has no category until it's complete.

**Start**:
One rider's place in one act; start fees are counted per start, at most a cap per rider.
_Avoid_: Act, Kür (for this meaning)

**Withdrawal** (Abmeldung):
Taking an act back after the Meldeschluss; it leaves the timeplan, but its start fee stays unless the fee is waived.
_Avoid_: Cancellation, deletion

### Categories and finals

**Category** (Kategorie):
A discipline and an age class in which acts are ranked against each other, e.g. "Einzel weiblich U13" or "Kleingruppe Expert".
_Avoid_: Altersklasse, Wertungsklasse, class

**Age class** (Altersklasse):
The age part of a category, e.g. U13 or 70+: a minimum age and an age the riders are under on the determining day, either left open (U11 has no minimum, 70+ no upper age); a rider whose birthday is on the determining day stays in the younger class. Which birthdays it takes follows from the determining day, so a new season moves every age class along. Groups only have Junior Expert (under 15) and Expert.
_Avoid_: Category (for the age part only), birthday range (as what defines it)

**Heat** (Vorlaufklasse):
A named group of categories of one discipline whose acts are ranked together to fill finalist slots, e.g. Junior Expert (U11–U15), Expert 1 (U17–U21) and Expert 2 (U23 and older) of Einzel männlich. Every category belongs to one, group categories too (a category without one only gives a warning). It runs its preliminary round as its categories' blocks and fills the slots of at most one final; clubs never pick it, it follows from the category (ADR 0013, ADR 0014). It has a readable **name** ("Einzel männlich – Expert 1 (U17–U21)"), which people read everywhere (jury registration, structure tree, editors), and a short **code** ("E EM 1") for tight spaces and for references in competition files; both are unique (ADR 0017). The description is an optional extra.
_Avoid_: Vorlauf (that is its preliminary round), Block, Vorlaufblock, round

**Preliminary round** (Vorlauf):
A heat's first round, whose ranking fills the finalist slots. With fewer acts than the heat's threshold (5 for Expert, 6 for Junior Expert by default) the tool suggests skipping it, and the organizer decides; a skipped heat's acts start directly in its final (ADR 0014).
_Avoid_: Heat, Vorlaufklasse, Qualifikation

**Final** (Finale):
The final round of any discipline, groups included, with reserved finalist slots for the best of its heats. A group category has its own heat and final; groups start in the final, as their heat's preliminary round is skipped by default (ADR 0015). Like a heat it has a readable **name** ("Finale Einzel männlich Expert") and a short **code** ("E EM"), both unique (ADR 0017).
_Avoid_: Finalrunde

**Finalist slot** (Finalplatz):
A reserved start in a final, named after the **code** of the heat that fills it, e.g. "1. Finalist (JE EM)", filled with an act of that heat once the heats are ranked. A heat whose preliminary round is skipped leaves its slots unused; a group final has one such slot for its heat.

**Direct act** (direkt im Finale startende Kür):
An act of a heat whose preliminary round is skipped: it starts in the final as an act, with its own progress and its category's times, judged by the final's jury, in the start order the organizer sets among the finalist slots.
_Avoid_: Finalist (it fills no slot)

### Timeplan and event day

**Timeplan** (Zeitplan):
The order of everything on the competition days, from which the expected times are predicted.
_Avoid_: Schedule, Ablaufplan

**Block** (Startblock):
A timeplan entry that is the home of one **Category** or one **Final**, whose starts run there by default. It can hold any acts and finalist slots, of several categories and finals, and they may interleave (ADR 0036). An emptied block whose starts all run in one other block shows as part of it, under both names.
_Avoid_: Heat, Vorlauf, Vorlaufklasse, Session

**Custom entry** (eigener Eintrag):
A timeplan entry without acts, e.g. the opening, a lunch break or an award ceremony.

**Internal timeplan entry** (Interner Zeitplaneintrag):
A custom entry only the organizer team sees, e.g. a jury meeting; it takes its time in the timeplan, but public screens show a break.
_Avoid_: Hidden entry, private entry

**Break** (Pause):
A pause inside a block, with a planned length.

**Rerun** (Wiederholung):
A second run of an act or finalist slot that has begun, as its own slot in any open block, with the same **Start number** and durations. The first run stays done (ADR 0037).
_Avoid_: Reset, restart

**Warm-up** (Einfahrzeit):
Time before a block for its riders to warm up; small consecutive categories share one.

**Act time** (Kürzeit):
The maximum length of an act's performance in a category.

**Judging time** (Wertungszeit):
The time the jury gets after each act before the next one starts.

**Delay** (Verzug):
How far the live event runs behind or ahead of the timeplan.

**Check-in**:
A rider confirming their presence at the event desk; advisory, it doesn't remove anyone.

**Startlist** (Startliste):
The order of acts with their expected start times. Until an Organizer approves it (once per competition), only the organizer team sees it and the complete **Timeplan**; the Organizer can revoke the approval at any time. Meanwhile the list of all acts is for logged-in users only (clubs keep registering), without the start order.

**Start number** (Startnummer):
The event-wide number of a start: an **Act** in its own run (its **Preliminary round**, or as a **Direct act**), or a **Finalist slot**, so an act has another number in the final. Until the numbers are **sealed** (festgeschrieben) they count the planned starts in timeplan order and follow every change. Once sealed they never change: a withdrawn or deleted start leaves a gap, a later start gets the next number. Independent of publishing the **Startlist**. Not the act's order within its category (ADR 0040).

**Info board** (Info-Board):
The public screen in the hall showing what's running now and next.

**Info board state** (Zustand des Info-Boards):
What the info board shows during a **Custom entry** or a **Break**: a named set of blocks (clock, countdown, next item, random photos, ceremony, break image), shown together or one after the other. The organizer team defines the states and picks one per entry and break; each state also says whether the entry's or break's name and the board's sidebar show. While the music control shows a step of the **Award ceremony**, the ceremony screen takes the whole area (ADR 0043).
_Avoid_: Layout, scene, template

**Moderation screen** (Moderation):
The screen for the announcer with the current and next act and the delay.

**Display** (Anzeige):
A screen in the hall that shows the event and isn't operated: the info board and the moderation screen. The info board is only for a **Paired display** or a logged-in browser.

**Paired display** (gekoppelte Anzeige):
A display that a user with the music control permission confirmed with a **Pairing code** and named. It then shows the info board without a login, until it is unpaired (Entkoppeln) or the competition's last day plus one is over. It may also load every downloaded video. A logged-in browser showing the board is not a paired display.

**Pairing code** (Kopplungscode):
What an unpaired board shows, as a 6-digit PIN and a QR code, until a user confirms it. It is one-time, and ends after 24 hours; a board then asks for a new one by itself. The board proves it is the one that asked with a pairing secret it keeps to itself.

### Money

**Start fee** (Startgeld):
The fee per start, at most a cap per rider.
_Avoid_: Meldegebühr, entry fee

**Jury fee** (Jurygebühr):
The fee per missing jury deployment, paid with the start fees.
_Avoid_: Strafgebühr, penalty

**Amount due** (Betrag, Soll):
What a club owes: its start fees plus its jury fee, less its fee waivers.
_Avoid_: Invoice, Rechnung

**Booking** (Buchung):
A movement of money on the event account as recorded by the organizer, with an amount (negative for money going out), a date and a note; it is a payment, unassigned or ignored.
_Avoid_: Transaction, Überweisung (for the record)

**Payment** (Zahlung):
A booking assigned to a club: money the club paid, or a refund to it when negative.
_Avoid_: Booking (for one that isn't assigned)

**Refund** (Rückzahlung):
A negative payment: money the organizer paid back to a club.

**Unassigned booking** (nicht zugeordnete Buchung):
A booking not assigned to a club yet, e.g. a transfer whose reference names no club.
_Avoid_: Unknown payment, Fehlbuchung

**Ignored booking** (ignorierte Buchung):
A booking that has nothing to do with the event, e.g. account fees; it counts for no club.

**Paid** (Gezahlt):
The sum of a club's payments.

**Open amount** (Offen):
What a club still has to pay: its amount due less what it paid; negative when it overpaid.

**Fee waiver** (Gebühr erlassen):
The organizer dropping fees, always in full and with a waiver reason: for a club all its fees (start fees and jury fee), for a rider all their start fees, for an act its start for every rider. It lowers the amount due; it is never a booking.
_Avoid_: Rabatt, discount, Gutschrift (for a waiver)

**Waiver reason** (Grund):
Why a fee was waived, e.g. "Veranstalter", "befreundeter Verein", "Attest"; only the organizer team sees it.

### Jury

**Judge** (JurorIn):
A person a club registers to judge, or to count dismounts.
_Avoid_: Juror, Kampfrichter, Wertungsrichter

**Linked judge** (verknüpfte JurorIn):
A judge created from one of the club's riders; name, birthdate and club are read live from the rider, and the link ends only when the rider is deleted (the judge is deleted with them or kept as an unlinked copy).

**Trained judge** (geschulte/r JurorIn):
A judge trained per the IUF Rulebook; only trained judges judge Technik or Performance, and they must be at least 15 on the first competition day.
_Avoid_: Licensed judge (there's no judge register yet)

**Dismount counter** (AbstiegszählerIn):
An untrained judge who only counts dismounts and doesn't count towards the jury obligation.
_Avoid_: Hospitation, helper

**Task** (Aufgabe):
What a judge does in a jury unit: Technik (T), Performance (P) or Abstiege (A).
_Avoid_: Role, Rolle (for this meaning)

**Jury unit** (Jury-Einheit):
What judges register for and are assigned to: the Vorlauf of one heat, or one final. It lives on the heat or final itself (ADR 0016) and has its own settings: whether judges can register for it, its jury deployments and the judges it needs per task. Its day is derived from the timeplan. A skipped Vorlauf takes no registrations; registrations it already had keep counting and are flagged for the jury lead to move.
_Avoid_: Jury category (gone), Category (without "Jury-"), Wertungsklasse

**Jury session** (Jurydurchgang):
The set of a jury unit's categories that one jury judges; a unit has one by default and only the Jury lead splits it. Registration stays per unit. (ADR 0019)
_Avoid_: Jury unit (the whole heat or final), Jury category (gone)

**Seat** (Platz):
A numbered place of a task in a Durchgang (T1.., P1.., A1..) at the physical jury table; every assignment occupies exactly one, and a seat can be empty. It is stored as the local number; in a Double jury the displayed number adds the Seat offset (T6). A **Reserve seat** is a seat of its own kind. (ADR 0020, ADR 0027, ADR 0029)
_Avoid_: Slot, Position

**Reserve seat** (Ersatzplatz):
A place for a reserve judge, numbered apart from the regular seats of its task (Ersatz T1); the Jury lead plans a number of them per task and Durchgang (1 by default, 0 for none). A reserve is pulled onto a regular seat when its judge is **Absent**; an empty reserve seat is only a note, never a warning. (ADR 0029)
_Avoid_: Substitute seat, Spare

**Absent** (fehlt):
An assignment the Jury lead marks as missing on the day: it stays as history but frees its seat and its judge, and is left out of the published plan and the warnings. An empty regular seat after an absence stays a warning. (ADR 0029)
_Avoid_: No-show, Cancelled

**Double jury** (Doppeljury):
Two or more whole Jury sessions of the same planned day that the Jury lead links because their juries share one table and one set of seat numbers; a session is in at most one, and a judge sits in one session of it. The link itself carries no timing. (ADR 0027)
_Avoid_: Parallel jury, Jury pair

**Seat offset** (Platzversatz):
The number added to a session's local seat numbers of one task in a Double jury, so the first session sits at T1 to T5 and the second at T6 to T10. **Reserve seats** take none. (ADR 0027)

**Ride warning** (Fahrwarnung):
A warning in the Jury plan that a linked judge rides in the block of a Durchgang (red) or in the block directly before or after it on the same day (amber); in a **Double jury** the blocks of all linked sessions count. It never blocks the assignment.

**Ride conflict** (Fahrkonflikt):
A linked judge's rider has an act (also as Ersatzfahrer) in a category of a heat; nobody, Organizer and Support included, can newly register that judge for the heat's Vorlauf. A conflict that arises later (new act, changed category, rider added as replacement) is kept, counted and flagged for the Jury lead and in the club's warnings. Distinct from the **Ride warning**, which is about blocks in the Jury plan and never blocks. Finals are not checked yet (#408).

**Jury deployment** (Juryeinsatz):
One unit of jury work; the Vorlauf of a heat counts 2 by default, a final 1, and the jury lead can change both per jury unit.
_Avoid_: Einsatz (alone), shift

**Jury obligation** (Pflicht-Juryeinsätze):
The jury deployments a club must provide: 4 for every started two of its acts.
_Avoid_: Quota

**Credited deployments** (angerechnete Einsätze):
The deployments a club's trained judges registered for as technical or performance judges, each jury unit once and at most their maximum; dismount-only registrations do not count, unless the organizer credits a different number.

**Jury plan** (Juryplan):
Which judge judges which jury unit in which task; published to the clubs after the judge registration deadline.
_Avoid_: Jury schedule, Einteilung

**Objection** (Einspruch):
A written complaint about a result, filed by the club representative with the jury lead within 30 minutes.
_Avoid_: Protest

### Awards

**Award ceremony** (Siegerehrung):
The ceremony honouring a category's or final's riders, with their acts' music.

**Award group** (Gruppe der Siegerehrung):
The acts honoured together, e.g. those of one category or of one single or pair final, in the ceremony's order. A group category is the award of its group final. An act can be in several groups with a different **Place** in each.
_Avoid_: Heat, Start block

**Place** (Platz):
An act's rank in an award group, entered by hand; ties share one. Only the first three appear on the info board's ceremony screen, and not before they are shown.

**Medal** (Medaille):
An award with a sticker for each regular rider of the first three places of a category, gold, silver and bronze. In a final, the podium places without a trophy get one, and with the competition's "trophy winners get a medal" the trophy places too.

**Trophy** (Pokal):
An award for each rider of a final's trophy places, and for each group act on a trophy place of its category (whose final it counts). The competition sets the trophy places: the podium (1–3) or only the winner.

**Kürfoto** (Kürfoto):
A photo linked to one act, shown on the info board when the ceremony screen shows the act's **Place**.
_Avoid_: Act photo, Bild

### Live events

**Live bus**:
Where command handlers publish events after their commit, and where the websocket gateway reads them (ADR 0038). Nothing is stored; an event may be lost.

**Topic**:
What a client of `/api/ws/live` subscribes to, e.g. `timeplan` or `user.<id>`. Each has exactly one audience rule.
_Avoid_: Channel (that is audio), subject (only for the broker's name of a topic)

**Notice**:
An event without data, "the topic changed": the client refetches through the normal query.
_Avoid_: Notification

**Resync**:
The message telling a client that events may be missing and it has to refetch everything.

**Gateway** (live events):
The server side of `/api/ws/live`: it forwards an event to a socket only if its viewer may see the topic at that moment.

### Audio setup

**Player** (Player):
A device that plays the music: the **Web player** (a browser tab, one stereo output), the server's own sound card, or the `cup-player` program. Only one player is active at a time.
A player is **known** from its first connection until it is removed, and **connected** while its connection is open. A known player that is away keeps its place, and being selected, for about 20 s, also after a server restart.

**Audio setup** (Audio-Setup):
The admin view that configures outputs, their channels, levels and scenes for all players. See ADR 0032.

**Source kind** (Quellenart):
What is playing: act music, other music or an announcement. Routing is set per source kind, never per song.

**Output** (Ausgang):
A named mono or stereo destination such as "Act", shared by all players.

**Output binding** (Kanalzuordnung):
The physical channels of one player's device an **Output** plays on.

**Mixer target** (Mischpult-Ziel):
A named, controllable parameter of an audio interface's own mixer, such as a mic mute or a mix level; bound to a vendor control per player.

**Mixer backend**:
The player-side code that reads and writes one interface type's **Mixer targets** (ALSA first).

**Scene** (Szene):
A set of levels and mutes for **Outputs** and **Mixer targets**. A **State scene** (Zustandsszene) applies automatically while a **Source kind** plays or nothing does; a **Manual scene** (manuelle Szene) is triggered by hand and ends at the next change of state.

### Storage

**Stored file**:
A file the tool keeps for an entity (a song, an image, a video, a backup), together with what is known about it: name, size, when it was created and which storage class and backend hold it. Asking whether it exists never needs the backend (ADR 0030).
_Avoid_: Blob, upload, asset

**Storage class**:
A kind of content with its own rules for where it may be kept: images, original songs, normalized songs, videos, database backups.
_Avoid_: Bucket, file type

**Storage backend**:
A named place files can be kept, such as the server's disk, the database itself, a Nextcloud share or an S3 bucket; several of one kind can exist, and each stored file remembers its own.
_Avoid_: Storage engine, driver, disk

**Storage route**:
The system-wide choice of which storage backend new files of a storage class go to; only combinations the class allows can be chosen (database backups: the server's disk only).
_Avoid_: Mapping, storage config

## Relationships

- Every entity has one **ID**, which never changes; its **Name** and **Code** can be edited without touching anything that refers to it.
- A member of the **Organizer team** holds one or more **Roles**; the same user can also be a **Club contact**, and neither widens the other.
- A **Stored file** belongs to one **Storage class** and sits on one **Storage backend**; the **Storage route** only decides where the next one goes, so changing it leaves existing files where they are.
- A **Club** has **Riders**, registers **Acts** and **Judges**, and owes an **Amount due**.
- A **Club mail** gives each selected **Club** its own mail, to its **Club contact** and **Club representative**; addresses the organizer types in get one each, with the data of the club they're assigned to.
- An **Act** has one or more **Starts**, one per **Rider**; a group's **Replacement riders** have starts too.
- A **Rider** is in at most one **Pair**, or has at most one **Pair request** instead; a pair request is one **Start**.
- An **Act** belongs to one **Category** once it is complete; a withdrawn act keeps its category but starts nowhere (the startlist and timeplan leave it out); a **Category** belongs to at most one **Heat**, all of whose categories share its discipline.
- The best acts of a **Heat** fill the **Finalist slots** reserved for it in a **Final**; a final takes its acts only from the heats its slots name, and its categories are theirs. A heat fills at most one final.
- A **Heat** runs its **Preliminary round** as the **Blocks** of its categories; it has no block of its own. When the preliminary round is skipped, those blocks stay but run none of its acts, and its acts are **Direct acts** of its final.
- A **Block** has one home **Category** or runs one **Final**; its acts may interleave (A1, A3, A2, A4), each keeping its own category, heat and durations. A **Heat** belongs to the earliest **Block** holding its acts. **Custom entries** and **Breaks** fill the rest of the **Timeplan**.
- A **Judge** may be a **Linked judge** of one **Rider** of the same club (a rider is linked to at most one judge). A **Judge** registers for **Jury units** (the Vorlauf of a **Heat**, or a **Final**) for **Tasks**; the **Jury plan** assigns each judge at most one task per jury unit.
- A **Double jury** links two or more **Jury sessions** of one day; each has a **Seat offset** per **Task**, and no two linked sessions overlap on a **Seat** number. On the timeplan, interleaved acts of separate heats overlap: an act starts when the floor and its own heat's jury are free (ADR 0027).
- A **Linked judge** gets a **Ride warning** for a **Jury session** that sits in or next to a block the rider rides in, or whose **Double jury** partner does.
- The Jury plan warns when sessions of two **Jury units** alternate (within one **Block**, a start of one lies between two starts of the other) without a **Double jury**, and when the sessions of a **Double jury** are planned on different days.
- A **Linked judge** can't be registered for the Vorlauf of a **Heat** whose categories the rider rides in (a **Ride conflict**); a conflict that arises later is kept and flagged.
- A **Booking** is a **Payment** of one **Club**, an **Unassigned booking** or an **Ignored booking**; a club's **Paid** amount is the sum of its payments, set against its **Amount due**.
- A club's **Credited deployments** below its **Jury obligation** cost a **Jury fee** per missing **Jury deployment**.
- A **Fee waiver** applies to a **Club**, a **Rider** or an **Act**; it lowers the **Amount due** but never the **Jury obligation**, except for a withdrawn act.
- A **Source kind** is routed to a list of **Outputs**, each with a gain; an **Output** is bound to physical channels per **Player** by an **Output binding**.
- A **Scene** sets levels and mutes on **Outputs** and **Mixer targets** and never changes routing; a **Manual scene** replaces the **State scene** until the state changes.

## Example dialogue

> **Club contact**: "Lea rides a single and is a replacement rider in our Großgruppe — is that two starts?"
> **Organizer**: "Yes, two starts, so two start fees, but at most the cap per rider. The Großgruppe is one act, and since your club created it, it counts for your jury obligation."
> **Club contact**: "Our Kleingruppe only has two regular riders yet."
> **Organizer**: "Then it's an incomplete group: no category, but it already pays its starts and counts as an act for your obligation."
