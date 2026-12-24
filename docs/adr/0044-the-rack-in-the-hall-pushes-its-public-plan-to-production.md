# The rack in the hall pushes its public plan to production

During the event the server runs on a rack in the hall, on a copy of production (`make download`). It isn't reachable from the internet; production is, but its data goes stale. So the rack pushes the public plan to production, which shows it to visitors.

**What is pushed** is what an anonymous visitor of the rack gets: the categories, the start list, the public timeplan with its predicted times, and whether the start numbers are sealed, or just "not published". One typed JSON document, stored as it is. Production shows it in the queries of the public start list (`startlist`, `predict_timeplan` for the public, `list_categories?public=true`, the flags of `get_system_status`) and computes nothing of it from its own data. The organizer team's internal views stay production's own.

**The roles come from the system config, never from the database**, which is copied in both directions. A server with `push_url` (`RACK_PUSH_URL`) is the rack; one with only `token` (`RACK_TOKEN`) accepts the push; any other server is neither. A copy on a laptop or a preview is not locked by a switch it copied.

**The switch is a row.** `rack_takeover` holds at most one row: it exists while the rack is in charge, with the last plan. Turning the switch off deletes it, so no old plan comes back later. While it exists, the accepting server refuses every command and the player's websocket in one middleware, except logging in and out, the password reset, the push, the switch, `reload_db` and the poll of paired displays. A refused player socket is opened and closed with `ACCESS_LOST` and the reason, since a browser can not read a refused upgrade: the web player stops retrying until it is reloaded or reconnected by hand, the CLI player waits its longest pause. Sockets already open stay. Pushes are refused while it doesn't exist, which the rack shows.

**The rack never keeps the row.** A copy of production may contain it (switch turned on before `make download`, or a download during the event). The rack ignores it and deletes it before every push, so `make sync-up` brings back a database with the switch off, which ends the rack's time once production loads it with `reload_db`.

**Order.** Every push carries when the rack read the plan; production keeps the newer one and refuses one from more than five minutes in the future, so a wrong clock can't block all later pushes. The rack pushes after every change of the start list or timeplan (the live bus, ADR 0038), every 20 s otherwise, and every 5 s after a failure. A shown plan that arrived more than 70 s ago is marked "Stand: … Uhr".

## Consequences

- Rack and production need the same release: the document is typed. A stored plan the running release can't read counts as not published, until the next readable push or until the switch is turned off.
- Downloading again during the event throws away what happened on the rack, as before. The rack then pushes that older state with a newer time.
- Changes on production made before the switch was on, and after the download, are lost by `make sync-up`, as before. Turn the switch on first.
- Production's background work (mails still pending, normalization, video downloads, image refreshes) keeps running and writing.
- A backup taken while the switch was on brings the switch back when restored; it can be turned off.

## Considered options

A separate program on the rack that reads its API and writes to production would need its own deployment and credentials. Copying the database up during the event would publish internal data and overwrite production. Tables for the pushed entities would duplicate the schema for data that is only displayed.
