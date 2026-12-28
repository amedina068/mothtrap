# QA persona council for Mothtrap

This folder is the app pack of the `qa-persona-council` skill. The council tests the whole app as black-box users: mobile, UX, angry, technical, non-technical, accessibility and permissions. The personas get no source code. They get only an app URL, the accounts and the feature catalog.

## Files

| File | Content |
| --- | --- |
| `FEATURES.md` | Each user-facing feature with its role, location, expected behavior and QA steps. |
| `BOOT.md` | How `up.sh` boots an instance, the instance facts, and the options. |
| `up.sh` | Boots one isolated instance with demo data and persona accounts. |
| `down.sh` | Removes one instance, or all council instances. |

## Run the council

1. Open Claude Code in the main checkout of Mothtrap.
2. Ask: "Run the QA persona council against Mothtrap."
3. The director skill boots one instance for each persona, starts the seven personas in parallel, and starts `qa-master` with their reports.
4. Read the findings and the fix slices in `.council/qa-<date>/`.
5. Select the slices to fix. The director fixes each slice in its own worktree with a failing test first, and opens one PR for each slice.
6. The persona that found a problem tests the fix on an instance of the fix branch.

## Before the first run

- Build the image one time: `docker build -t mothtrap-qa:local .` (or let `up.sh` build it).
- Make sure that Chromium is at `/usr/bin/chromium`, or that Chrome is installed.
- Free the ports 18081 to 18087.

## Persona accounts

| Role | Email | Organization |
| --- | --- | --- |
| owner | `ana@example.com` | Example Inc |
| admin | `ben@example.com` | Example Inc |
| member | `cleo@example.com` | Example Inc |
| outsider | `omar@example.com` | Other Corp |

The passwords are in `instance.json`. They are test values for a local instance only.

## Limits

- Email goes to the container log (`MAIL_MAILER=log`). Read it with `docker logs <name>`.
- The tests of the chat and webhook channels can reach only public addresses. Loopback and private addresses are blocked by design.
- The first setup page needs an empty instance: `QA_EMPTY=1 qa/up.sh qa-setup 18088`.
- The features in "Planned features" of `FEATURES.md` are not in every build.
