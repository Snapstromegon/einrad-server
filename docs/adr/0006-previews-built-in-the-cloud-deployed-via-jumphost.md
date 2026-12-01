# PR previews built in the cloud and deployed through a jumphost

Every non-draft PR into `2027` from a branch of this repo (dependabot and forks are skipped; the `preview` label forces one) gets its own preview instance, and every push to `2027` updates the central 2027 instance; both run on the `einrad-server` VM in the home network behind the `caddy` VM. That VM can't be reached from GitHub's runners, has 2 cores and ~35 GB of disk, and used to build the binary itself. We decided that GitHub-hosted runners build the release binary and run Ansible themselves, reaching `einrad-server` and `caddy` with `ProxyJump` through a jumphost in the home network, as a dedicated `deploy` user. The jumphost won because it needs nothing new hosted at home, GitHub carries the concurrency and the compute of parallel PR builds, and it is how production is already deployed (a GitHub-hosted runner runs Ansible over SSH with a cloud-built binary).

## Considered options

- **Jumphost** (chosen): nothing new to run or patch at home; the deploy is the same Ansible a person runs by hand.
- **Self-hosted runner** on the VM: it would reach the VM directly, but builds would compete with the running instances for 2 cores and the disk, run one at a time, and a public repo's workflows would execute on a home machine.
- **Webhook receiver** at home that pulls and deploys: a new service to write, expose, authenticate and keep running, and the deploy logic would live outside the workflows.

The price of the jumphost is that a private key with passwordless sudo on `einrad-server` and `caddy` lives in GitHub secrets (environment `home`). It is limited by the `deploy` user on the jumphost: no shell, and its keys may only forward to port 22 of `einrad-server` and `caddy`. The jumphost's host name and port live only in those secrets and are never written to the repo, workflows or logs.

## Decisions made along the way

- **Release builds everywhere.** Previews were first planned as debug builds for speed; they switched to the same static musl release build as production, because the frontend is only embedded in release builds and a preview should run what production runs. It is a plain release build without debug info: line tables (`debug = "line-tables-only"`) were tried first, but they made the binaries about four times larger (≈135 MB instead of ≈35 MB) and every deploy upload slow, so they were dropped; a debug build is the tool when file and line are needed.
- **Cloud-only builds.** The build host (building on the VM) is removed; a reusable workflow builds `einrad-server` and `seed_demo` as a workflow artifact for the previews and the central 2027 instance. Production's `build-binary.yml` stays as it is until production switches.
- **`deploy` owns the apps on `einrad-server`.** The services run as `deploy` from its home directory, so the playbooks need no `become_user`.
- **One Caddy file per site.** The Caddyfile imports `/etc/caddy/sites/*.caddy`; a preview adds and removes only its own file, and existing sites stay untouched.
- **Previews are reseeded on every push** with `seed_demo`; they hold no data worth keeping, and a fresh database means a migration change never meets stale data.
- **Mailpit for previews only.** Previews send their mail to a Mailpit on `einrad-server` (UI behind Authelia), so demo data never mails anyone. The central 2027 instance sends real mail.
- **One shared GitHub environment for the PR previews.** Every PR's deployment is in the environment `preview` (transient, with "Preview of PR #<n>" as description and the PR number in the payload) instead of `preview-pr-<n>`: the workflow token can't delete environments, so one per PR made the Environments list grow without end. It works because each PR's timeline still links to its own deployment, and a new deployment doesn't make the others inactive (checked with two draft PRs). Teardown and the nightly reconcile mark the deployments of closed PRs inactive and delete them, and still recognise the old `preview-pr-<n>` environments.
- **A clean preview on demand.** The label `preview-clean` deploys a PR's preview without demo data: every run wipes the instance (database, `data/`, `secrets.env`, what the first-run setup wrote) and starts it with only the env file, so the real first-run experience and the migrations against nothing can be tried. It uses the same URL and shared environment as the demo preview and does not force a preview: the label only switches the mode of a preview that exists anyway (non-draft, or labelled `preview`), so a clean preview of a draft needs both labels and the nightly reconcile's rule is unchanged. The mode follows the labels on every run, so removing it (`unlabeled` triggers a run, but only for a PR with a preview) brings the demo preview back. The instance sits in first-run setup behind a fixed `SETUP_TOKEN` (ADR 0011), taken from the secret `PREVIEW_SETUP_TOKEN` in the environment `home` and handed to the playbook through the environment, never `-e`, with `no_log` on the tasks that handle it; without the secret the deploy fails early. Previews are not behind Authelia, so for a clean one the token is the only protection of the wizard. Because the shared unit template requires `secrets.env`, the clean instance gets a drop-in that loads only the env file, rather than weakening the template for every preview.
- **The central 2027 instance keeps its data**: a backup, then the migrations; a manual run with `reseed` recreates the demo data.

## Consequences

- Backtraces from deployed binaries show function names but no file and line.
- Production still deploys `latest-build` from `main`; switching it to `latest-2027` is a later, explicit step.
- In the Ansible inventory the group `preview` and `deploy/preview.yml` are the central 2027 instance, not a PR preview.
- A PR's preview deploys with that PR's own `deploy/`, so a PR can change how previews are deployed, but also break its own preview.
