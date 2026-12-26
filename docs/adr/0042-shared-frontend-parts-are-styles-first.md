# Shared frontend parts are styles first, elements only where they carry behaviour

Views grew up to 94 kB, several of them with their own copy of a message box, a popup question, a loading state or a password rule, and admin and club pages drew the same things differently. We share them in three forms, and take the first that works:

1. **A shared style** (`styles/`), for what is only look: tables, buttons, inputs, chips, cards, toolbars. The markup stays native and in the view.
2. **A template function or a DOM-free module**, for repeated markup or logic that must stay in the view's own tree: password fields, the loading/error state of a task.
3. **An element** (`components/ui/`), for behaviour or a look that must not differ between pages: `cup-banner` (tone and announcement), `cup-dialog` (open, dismiss, return the focus).

We deliberately have **no `cup-button`, `cup-input` or `cup-field`**. A control inside another shadow root is not part of the view's `<form>`: it is missing from `FormData`, Enter no longer submits, validation and password managers lose it, and `<label>` can't reach it. Buttons and inputs stay native and get their look from the shared styles.

Elements take **properties in and send events out**, own what every use has (the tone's icon, the title, the close button) as attributes and named slots, slot the rest so the page's styles still apply to it, and use only the colour tokens (ADR 0008). One exception: where an element needs a command's result, e.g. to close its editor only on success, the page passes the command runner in as a property (`change` of `cup-judges-units`).

`cup-dialog` is a `popover="auto"`, not a `<dialog>` with `showModal()`: it keeps what the questions it replaces did, a click on the backdrop dismisses it without more code. The price: the page behind is not inert, and the focus stays on the opener until the user moves it into the dialog.

A view that holds several features is split **by feature, not by widget**: `components/<view>/cup-<view>-<feature>.ts`. A feature element owns the state only it uses (its open row, its draft); the page owns loading, reloading and the command in flight, so one failure banner and one reload serve all features. `components/judges/` is the example.

## Considered options

- **A component library or web-component kit**: a dependency and a second theme to map onto our tokens.
- **Elements for every control** (form-associated custom elements): re-implements what native controls already do, per control.

## Consequences

- `cup-banner` replaces the `.error-banner` … classes of `adminStyles` and `.banner` of `clubPortalStyles`. The classes stay until the pages still using them are moved; new code uses the element.
- Buttons and chips still have two densities with two shapes (admin: compact and square, club: large and round). They share the tokens, not the rules.
- Element behaviour that needs a browser (focus, Escape) has no unit test; the frontend tests run without a DOM. Logic that can be tested lives in DOM-free modules.
