# Every role has a demo user

The demo file (`demo-data.toml`) has a login for every role: Systemadmin, Veranstalter, Support, Juryleitung, Kasse, Check-in, Musiksteuerung, Moderation, Musikprüfung and Fotograf. The password is the part of the email before the `@`, and the logins are listed at the top of the file and in the README.

We want this so that every screen and every permission can be tried in a demo or a preview without granting a role by hand, and so that a role nobody can log in as is noticed at once. A role without a demo user is also a role that nobody looked at in the UI.

**Whoever adds a role adds its demo user in the same change**: a `[[users]]` entry in `demo-data.toml` with the role, and its line in the login list at the top of the file. The role goes into `Role::ALL` in `src/roles.rs` too. Adding a variant to `Role` stops compiling at the match next to `Role::ALL` until it is handled, and the unit test `every_role_has_a_demo_user` in `src/demo.rs` fails while no demo user has the role. Agents: don't weaken or skip that test, add the user.

Demo users are for demos and previews only. Their passwords are public, so they must never be created outside the demo data (the first-run setup and the seed create only the system admin).
