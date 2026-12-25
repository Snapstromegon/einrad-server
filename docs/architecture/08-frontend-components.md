# Frontend components

The rules and their reasons: [ADR 0042](../adr/0042-shared-frontend-parts-are-styles-first.md). This page says what there is.

## Where things live

| Folder in `frontend/src/ts` | What |
|---|---|
| `styles/` | Shared looks: `base` (reset, icons), `admin`, `club-portal`, `auth`, `card-table` (tables as cards on phones), `theme` (pin a part to a scheme) |
| `components/ui/` | Shared elements and templates, usable on any page |
| `components/<view>/` | The features of one view that was split |
| `components/elements/` | Elements for one domain (rider picker, timeplan, …) |
| `components/views/` | One per route |

## Shared parts

| Part | Use |
|---|---|
| `<cup-banner tone="error\|warn\|ok\|info">` | A message with its tone's icon; `icon="lock"` shows another one. Slot the text, and buttons as `slot="actions"`. `dismissible` adds the close button, which fires `dismiss`. Margins come from the page's stylesheet. Error messages don't print. |
| `<cup-dialog heading="…" @closed>` | A question or small form over the page. Buttons go in as `slot="actions"`; `warning` puts a warning icon next to the title, for when something gets lost. Render it to open it, stop rendering on `closed`, close it with `close()`. Escape and the backdrop dismiss it, so dismissing must be the safe answer. 32rem wide unless the page sets `--dialog-width`. |
| `renderLoaded(task, what, complete, loading?)` | A `Task`'s value; `loading` ("Lade …") or the failure before the first one. Keeps the value while reloading. |
| `passwordFields()`, `getProblemWithPassword` | A new password with its repetition, and the rule for it. |

`/gallery.html` shows the elements in light and dark, on the dev server and on every instance. No page links to it.

## Adding one

- Only for something used twice. Name it `cup-<thing>`, one per file, and register it in `HTMLElementTagNameMap`.
- Props in (`attribute: false` for objects), events out (`CustomEvent`, named after what happened).
- What every use has (an icon, a title, a close button, a row for buttons) belongs to the element, as an attribute or a named slot, never as markup each page repeats.
- Other content is slotted; style it in the page. Colours only from the tokens (`test/literal-colors.test.js`).
- Keep form controls native and in the view's tree.
- Only error banners show line breaks. Write their text right after the `cup-banner`'s opening tag, or the template's newlines show too.
