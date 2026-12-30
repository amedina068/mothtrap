# Mothtrap feature catalog for QA

This file lists each user-facing feature of Mothtrap, as a user sees it. Each feature gives the role that uses it, the location, what it must do, and numbered QA steps with the expected result.

The QA persona council reads this file. A persona does not read the source code. If the app does something that this file does not describe, report it. If this file describes something that the app does not do, report it.

## How to read this file

- Each feature has a stable id: `F-01` and up. Use the id in each finding.
- "Role" uses the roles of the role table below.
- `<url>` is the app URL in `instance.json`. `<id>` is a record id that you read in the app. `<cli>` is the command prefix in `instance.json`.
- Text in quotes is the exact text that the app shows.
- "Planned" features are not in every build. If the build does not have a planned feature, write it in "Not tested" with the reason "not in this build".

## The instance

Each persona gets its own instance. `instance.json` gives these facts:

| Field | Content |
| --- | --- |
| `url` | The app URL, for example `http://localhost:18081`. |
| `accounts.owner` | Ana Example, owner of the organization "Example Inc". |
| `accounts.admin` | Ben Example, admin of "Example Inc". |
| `accounts.member` | Cleo Example, member of "Example Inc". |
| `accounts.outsider` | Omar Outsider, owner of a second organization, "Other Corp". Omar is also the instance owner. |
| `projects` | The id, the name, the slug and the organization of each project. Also its Mothtrap URL, its ingest URL (`/api/ingest/v1/batch`), its browser key and the hint of its server key. Only "Other API" has its full server key in `server_key`. |
| `ingest_url`, `browser_key` | The ingest URL and the browser key of "Storefront". |
| `cli` | The command prefix for the Mothtrap commands, for example `docker exec -i qa-technical mothtrap`. |
| `mail_log` | The command that shows the container log. The app writes each email to this log. No email leaves the instance. |
| `setup_url` | Only for an empty instance. The setup URL with its token. |

The demo data of "Example Inc":

- Two projects: "Storefront" (Laravel, 16 issues) and "Checkout web" (Vue, 14 issues). Some issues are resolved, some are muted, and two are regressions.
- The releases `2026.11.4`, `2026.11.5`, `2026.12.0` and `2026.12.1`, and the environments `production` and `staging`.
- Three alert rules for each project.
- Three notification channels: "On-call email" (`oncall@example.com`), "#errors on Slack" and "Incident bot" (a webhook). The Slack and webhook addresses are not real, so a test send to them fails.
- An open invitation for `dev@example.com`.
- Each project has a Mothtrap server key and a Mothtrap browser key. Rotate the server key on the Keys page to see a full server key value.

"Other Corp" has one project, "Other API", with no issues.

## Public docs

The technical persona can read these public docs. Do not open other files of the repository.

- README: `https://raw.githubusercontent.com/amedina068/mothtrap/main/README.md`
- Install guide for agents: `https://raw.githubusercontent.com/amedina068/mothtrap/main/INSTALL.md`
- OpenAPI file: `https://raw.githubusercontent.com/amedina068/mothtrap/main/docs/api/openapi.yaml`
- Ingest health: `https://raw.githubusercontent.com/amedina068/mothtrap/main/docs/ingest-health.md`
- Ingest protocol v1: `https://raw.githubusercontent.com/amedina068/mothtrap/main/docs/ingest-v1.md`
- The app also serves `<url>/llms.txt` and `<url>/skill.md`.

## The role table

An organization has three roles: owner, admin and member. An outsider is a user of another organization.

| Action | Owner | Admin | Member | Outsider |
| --- | --- | --- | --- | --- |
| See the projects, issues, releases, keys page, settings page, alerts, channels and members of the organization | Yes | Yes | Yes, except the restricted projects of other teams (404) | No, the app answers 404 |
| Resolve, mute, unresolve, assign and comment on issues, also in bulk | Yes | Yes | Yes | No |
| Create a project | Yes | Yes | No, 403 | No |
| Delete an issue, delete and discard, stop a discard | Yes | Yes | No, 403 | No |
| Change project settings, hide environments, delete a project | Yes | Yes | No, read-only | No |
| Create, edit, rotate, disable and enable keys | Yes | Yes | No | No |
| See the Mothtrap browser key and the hint of the server key | Yes | Yes | Yes | No |
| Create, edit, pause and delete alert rules | Yes | Yes | No | No |
| Create, edit, test and delete notification channels | Yes | Yes | No | No |
| See the emails of members and the open invitations | Yes | Yes | No, names and roles only | No |
| Invite a member or an admin | Yes | Yes | No | No |
| Invite an owner, give or take the owner role | Yes | No | No | No |
| Change the role of a member or an admin, remove them | Yes | Yes | No | No |
| Change the role of an owner, remove an owner | Yes | No | No | No |
| See, make, edit and delete teams, and select who can see a project | Yes | Yes | No | No |

Rules for every role:

- A project, an issue or any record of another organization answers 404, the same as a record that does not exist. A restricted project of another team also answers 404.
- A member who tries an admin action gets 403 "You do not have access to this page".
- The organization must keep at least one owner.
- An API token acts with the role of its user.

## Error pages

| Status | Title |
| --- | --- |
| 400 | The address is not set up for this instance. |
| 401 | "Log in to see this page" |
| 403 | "You do not have access to this page" |
| 404 | "We cannot find this page" |
| 419 | "This page expired" |
| 429 | "Too many requests" |
| 500 | "The server had an error" |
| 503 | "Mothtrap is not available now" |

The 403, 404, 419 and 500 pages have a "Go to projects" link. The 404 page of a missing issue also has "Go to issues".

---

## Account and access

### F-01 First setup

- Role: the operator of a new server, before any account exists.
- Location: `<url>/setup`. The container log and `setup-url` give the setup URL with its token.
- Must do: ask for three values, and create the owner account, the organization and the first project. Then show the first-event page. The page closes for good when the first user exists.
- Needs: an empty instance (`QA_EMPTY=1`). On a seeded instance, only do steps 8 and 9.

QA steps:

1. Open `<url>/login` on an empty instance. Expected: the app goes to `<url>/setup`.
2. Open `<url>/setup` with no token. Expected: the title "Find the setup URL", three commands with Copy buttons, and a field "Setup token or setup URL".
3. Paste a wrong token and click "Continue". Expected: the alert "The token in this URL is not correct. Copy the full setup URL again."
4. Paste the full setup URL from `instance.json` and click "Continue". Expected: the title "Set up Mothtrap" with three fields: "Name", "Email address" and "Password".
5. Submit the form empty. Expected: an error next to each required field.
6. Enter a short password, for example `password`. Expected: an error that the password must have 12 characters or more. A production instance has no rule for capital letters, numbers or symbols. Then enter `password1234`. Expected on a production instance: "This password is too common. Choose another one." The email of the account gives the same error.
7. Fill in a name, `owner@example.com` and a strong password. Click "Show the password". Expected: you can read the password. Click "Create your account". Expected: you are logged in and you see the first-event page of "My first project".
8. Open `<url>/setup` again. Expected: the login page with "This instance is already set up. Log in with your account."
9. Open `<url>/register`. Expected: 404. Mothtrap has no public sign-up.

### F-02 Log in and log out

- Role: every user.
- Location: `<url>/login`. The user menu at the bottom of the sidebar has "Log out".
- Must do: log in with email and password, remember the session if asked, limit wrong attempts, and log out.

QA steps:

1. Open `<url>/login`. Expected: "Log in", the fields "Email address" and "Password", "Remember me", "Forgot your password?" and "Log in". No sign-up link.
2. Log in as the owner. Expected: the projects page.
3. Log in with the email in upper case. Expected: the login works.
4. Log in with a wrong password. Expected: "These credentials do not match our records." The email stays in the field.
5. Enter a wrong password 6 times in one minute. Expected: "Too many login attempts. Please try again in N seconds." After N seconds, the right password works.
6. Open the user menu and click "Log out". Expected: the login page. The back button does not show a dashboard page with data.
7. Open `<url>/projects` when you are logged out. Expected: the login page. After login, the app opens the projects page.

### F-03 Forgot password and reset password

- Role: every user.
- Location: `<url>/forgot-password`, then the link in the email (read it with `mail_log`).
- Must do: send a reset link that works for 60 minutes and sets a new password.

QA steps:

1. Click "Forgot your password?" on the login page. Expected: "Forgot password" with the field "Email address".
2. Enter the email of the member and click "Email password reset link". Expected: "We have emailed your password reset link."
3. Read the email in the container log. Open the reset link. Expected: "Reset password" with the email filled in.
4. The page asks for the password one time. Enter a new password with 12 characters or more. Click "Show the password". Expected: you can read it. Click "Reset password". Expected: the login page with "Your password has been reset."
5. Log in with the new password. Expected: the login works. The old password does not work.
6. Open the same reset link again. Expected: an error that the link is not valid.
7. Ask for a reset for an email with no account. Expected: a clear answer. Write the exact text in your report.

### F-04 Two-factor authentication

- Role: every user.
- Location: `<url>/settings/security`, section "Two-factor authentication". At login: `<url>/two-factor-challenge`.
- Must do: turn on two-factor login with an authenticator app, show recovery codes, ask for a code at each login, and turn it off.
- Note: to make a code, use the setup key with TOTP (RFC 6238: SHA-1, 6 digits, 30 seconds).

QA steps:

1. Open "Settings", then "Security". Expected: the app asks for your password first (F-05).
2. Click "Turn on two-factor authentication". Expected: a dialog with a QR code, "Enter the code", and the setup key with a Copy button.
3. Click "Enter the code". Enter a wrong code. Expected: "The provided two factor authentication code was invalid."
4. Enter the right code and click "Confirm the code". Expected: "Save your recovery codes" with 8 codes. Click "I saved the codes". Expected: the page shows "Turn off two-factor authentication" and "Make new recovery codes". It does not show the codes again.
5. Click "Make new recovery codes" and confirm. Expected: "Save your new recovery codes" with 8 new codes. The old codes stop working.
6. Log out and log in with the password. Expected: "Two-factor authentication" with the field "6-digit code". The right code opens the projects page.
7. Log in again and use a recovery code. Expected: the login works. The same recovery code does not work a second time.
8. Click "Turn off two-factor authentication" and confirm. Expected: two-factor is off. The next login asks for no code.

### F-05 Confirm password

- Role: every user.
- Location: `<url>/user/confirm-password`. The app shows it before the security settings.
- Must do: ask for the password one time, then remember the check for 3 hours.

QA steps:

1. Open `<url>/settings/security`. Expected: "Confirm your password" with one field and "Enter your password to continue." When a button sent you to the page, the text also says "Then fill in the form or click the button again."
2. Enter a wrong password. Expected: an error, and you stay on the page.
3. Enter the right password. Expected: the security page opens.
4. Open the security page again in the same session. Expected: no password question.

### F-06 Profile, email change and email verification

- Role: every user.
- Location: `<url>/settings/profile`. After an email change: `<url>/email/verify`.
- Must do: change the name and the email. A new email must be verified before the user can use the dashboard.

QA steps:

1. Open "Settings". Expected: the "Profile" page with "Name" and "Email address", and the navigation "Profile", "Security", "API tokens", "AI agents (MCP)", "Appearance".
2. Change the name and click "Save the profile". Expected: "Profile updated." The new name shows in the sidebar.
3. Change the email to a new `example.com` address. Expected: the field "Current password" shows. Enter the password and click "Save the profile". Expected: a notice that the email is not verified, with a link to send the verification email.
4. Open `<url>/projects`. Expected: the app goes to "Verify your email address" with "Resend the verification email".
5. Click "Resend the verification email". Read the email in the container log. Open the link. Expected: the email is verified and the dashboard works again.
6. Enter the email of another user. Expected: an error that the email is taken.

### F-07 Change password

- Role: every user.
- Location: `<url>/settings/security`, section "Password".
- Must do: change the password after a check of the current password.

QA steps:

1. Enter a wrong current password and a new password. Click "Change the password". Expected: an error on "Current password".
2. Enter a new password and a different confirmation. Expected: an error on the confirmation.
3. Enter the right current password and a strong new password two times. Expected: "Password updated."
4. Log out and log in with the new password. Expected: the login works.

### F-08 Delete account

- Role: every user.
- Location: `<url>/settings/profile`, section "Delete account".
- Must do: delete the account after a password check, log the user out, and keep the data of the organization.

QA steps:

1. Click "Delete my account". Expected: a dialog that asks for the password and says that this cannot be undone.
2. Enter a wrong password. Expected: "The password is incorrect." The account stays.
3. As the member, enter the right password. Expected: you are logged out. The member cannot log in again.
4. As the owner, open "Members". Expected: the deleted member is not in the list. Their comments show "A removed user". Their issues have no assignee.
5. If you are the only owner of the organization, try to delete your account. Report what the app tells you about the organization that stays with no owner.

### F-09 Appearance and dark mode

- Role: every user.
- Location: `<url>/settings/appearance`.
- Must do: switch between "Light", "Dark" and "System". The browser keeps the choice.

QA steps:

1. Click "Dark". Expected: every page uses the dark theme at once.
2. Reload the page and open other pages. Expected: the dark theme stays.
3. Click "System" and set the browser color scheme to dark, then to light. Expected: the app follows the browser.
4. Open each page of the app in dark mode. Expected: all text, borders, charts, code blocks, badges and dialogs are readable.

---

## Organizations, projects and people

### F-10 Navigation, sidebar and project switcher

- Role: every user.
- Location: the sidebar on each dashboard page.
- Must do: show the current project, switch projects, and link to each page of the project and the organization.

QA steps:

1. Log in as the owner. Expected: the sidebar shows the logo, the project switcher, the group "Project" (Issues, Releases, Alerts, Keys, Settings), the group with the organization name (Projects, Members, Channels, Integrations), and the user menu.
2. Open the project switcher. Expected: the organization name, all projects with a check on the current one, and "New project".
3. Select the other project. Expected: its issue list opens. The switcher shows its name.
4. Open "Members". Expected: the group "Project" still links to the last project that you opened.
5. Collapse the sidebar. Expected: the sidebar shows icons only. Reload the page. Expected: the sidebar stays collapsed.
6. As the member, open the project switcher. Expected: no "New project".

### F-11 Organizations

- Role: every user.
- Location: the organization name in the sidebar and in the project switcher.
- Must do: keep the data of each organization separate. A user sees only the organization that the user belongs to.

QA steps:

1. Log in as the outsider. Expected: only "Other API" and the organization "Other Corp".
2. As the outsider, open the issue URL of a "Storefront" issue. Expected: 404 "We cannot find this page".
3. As the owner of "Example Inc", open `<url>/projects/<id of Other API>/issues`. Expected: 404.
4. As the owner, open "Members" and "Channels". Expected: only the people and channels of "Example Inc".

### F-12 Project list

- Role: every user.
- Location: `<url>/projects`. `<url>/` and `<url>/dashboard` go there.
- Must do: show one card for each project with its open issues and its activity of the last 24 hours.

QA steps:

1. Open `<url>/projects` as the owner. Expected: "Projects" with a card for "Checkout web" and "Storefront", sorted by name.
2. Read a card. Expected: the name, the platform, the id, an "<n> unresolved" badge, a 24-hour chart, "<n> events in 24 hours", and the time of the last event or "No events".
3. Click a card. Expected: the issue list of the project.
4. As the outsider, open the page. Expected: only "Other API".
5. As a member of an organization with no project, open the page. Expected: "No projects yet." and "Ask an admin of the organization to create a project."

### F-13 Create a project

- Role: owner, admin.
- Location: `<url>/projects/create`, or "New project" on the projects page and in the switcher.
- Must do: create a project with a Mothtrap server key, a Mothtrap browser key and the alert rules "New issues" and "Regressions". Then open the first-event page.

QA steps:

1. Click "New project". Expected: "New project" with "Name", the choice "What is your app?" with 10 options and none selected, and "Create the project".
2. Submit with no name. Expected: an error on "Name".
3. Enter "QA Shop API", select "Node.js" and click "Create the project". Expected: "Project QA Shop API created." and the first-event page of the new project.
4. Open the keys page of the new project. Expected: one Mothtrap server key, shown as a hint, and one Mothtrap browser key. No Sentry key and no Rollbar token.
5. Open the alerts page of the new project. Expected: the rules "New issues" and "Regressions", with the channels that these rules use in each other project.
6. As the member, open `<url>/projects/create`. Expected: 403.

### F-14 Setup guide (first-event page)

- Role: every user of the organization.
- Location: `<url>/projects/<id>/first-event`. The app opens it after the first setup and after a new project.
- Must do: show the Mothtrap URL, the browser key, a test command, and the snippets of the Mothtrap SDKs with the real values of the project, also a new server key. Show no Sentry or Rollbar values and no Sentry or Rollbar snippets. Check every 3 seconds until the first event arrives, then link to the issue.

QA steps:

1. Open the first-event page of a new project. Expected: "Setup guide" with the name of the project, the box "Waiting for the first event" and "What is your app?" with the tab of the platform open. With no platform, the choices have a border, and the text "Your new server key is ready. Choose your app to see it in the steps." is above them.
2. Open the tab "Other". Expected: the "Mothtrap URL", the new "Mothtrap server key" and the "Mothtrap browser key", each with a Copy button, and a `curl` command with the server key.
3. Click each Copy button. Expected: the button shows "Copied", and the clipboard holds the value.
4. Open each tab of "What is your app?". Expected: each snippet uses the real URL and the real key of this project. No snippet has `mts_...` or an example release. The title "Optional" is above the steps that are not necessary. A back end starts with "Install the SDK." and two lines for `.env`. The last necessary step sends a test error, and "Mothtrap waits for the error." is below it. After one minute, a list says what to check. Reload the page. Expected: the server snippets show `mts_...` with "Make a new server key". Click it. Expected: "Server key 2 is ready. The other keys did not change." and the new key in the snippets.
5. Copy the command of "Send a test error with curl" in the tab "Other". Run it in a terminal at once, with no change. Expected: within about 5 seconds, the page shows "First event received", the title "Mothtrap test event" and "Open the issue". You do not reload the page.
6. Click "Open the issue". Expected: the issue page of the test event. The menu does not have "Setup guide" now, and the keys page has a link to it.
7. Read "Where do alerts go?". Expected: the channels of the project, each with "Send a test". In an organization with no channel, one field for a Slack, Teams, Google Chat, Discord or other webhook URL or a PagerDuty integration key, and one line with the variables that turn email on.
8. In an organization with no channel, enter a webhook URL and click "Add the channel". Expected: "Channel added. It gets the alerts of <project>." and the channel with "Send a test". The name of the channel ends with the project, for example "Slack (<project>)". Open the alert rules of another project with no channel. Expected: "No one gets the alerts of <other project>." and "Use <channel>".

### F-15 Members and roles

- Role: every user can see the list. Owner and admin manage it.
- Location: `<url>/members`, panel "Members".
- Must do: list the people of the organization, change roles, remove people, and protect the last owner.

QA steps:

1. Open "Members" as the owner. Expected: "Members", the panel "Invite a person", the panel "Members" with "(you)" after your name, and the panel "Open invitations".
2. Change the role of Cleo from member to admin. Expected: "Cleo Example is now admin." The role stays after a reload.
3. Click "Remove" on a member. Expected: a dialog "Remove <name> from the organization?" that says that the person loses access and that their issues get no assignee. Click "Remove the member". Expected: "<name> was removed."
4. As the only owner, change your own role to admin. Expected: the error "The organization must keep at least one owner." The role stays owner on the screen and after a reload.
5. As the admin, open "Members". Expected: no role control and no "Remove" on the owner row. The role list has no "owner".
6. As the member, open "Members". Expected: names and role badges only. No emails, no invitations, no controls.
7. As the owner, change "Organization name" and click "Save the name". Expected: "The organization is now <name>." and the new name in the menu. As the admin, expected: no such field.

### F-46 Teams and access to a project

- Role: owner and admin.
- Location: "Teams" on `<url>/members`, and "Who can see this project" on `<url>/projects/<id>/settings`.
- Must do: limit a project to the people of some teams. For each other member, the project does not exist.

QA steps:

1. As the owner, open "Members" and click "Make a team". Enter "Payments", select nobody, and click "Make the team". Expected: "Team Payments created." The row says "No people yet." and "No restricted project."
2. Make a second team with the name "payments". Expected: the error "Another team has this name."
3. Open the settings of "Checkout web". Select "Only some teams can see this project" and no team. Expected: "Only the owners and the admins can see this project." Select "Payments" and click "Save the access". Expected: "Project access saved."
4. As the member, open the projects page, the sidebar, the project URL, `GET /api/v1/projects` and the MCP tool `list-projects`. Expected: no "Checkout web". The URL answers 404.
5. As the owner, edit the team and select Cleo. Expected: "Team saved." The project is back for the member.
6. Assign an issue of "Checkout web" to Cleo. Then remove Cleo from the team. Expected: the issue has no assignee, and the "Assign" menu of the project has no Cleo.
7. Delete the team. Expected: a dialog that names "Checkout web". After the delete, only the owner and the admin see the project.
8. As the member, open "Members". Expected: no "Teams".

### F-16 Invitations

- Role: owner, admin.
- Location: `<url>/members`, panels "Invite a person" and "Open invitations".
- Must do: make a one-time invitation link that works for 7 days. Mothtrap shows the link one time and sends no email.

QA steps:

1. Enter `new.dev@example.com`, select "member" and click "Make a link". Expected: a box "Send this link to new.dev@example.com." with a Copy field. It says that the link works one time and expires in 7 days.
2. Reload the page. Expected: the link is not shown again. The invitation is in "Open invitations" with the role, the expiry and the person who made it.
3. Invite the same email again. Expected: a new link. The old link stops working.
4. Invite the email of a current member. Expected: "This person is already a member."
5. Enter an email that is not valid. Expected: an error on the email field.
6. Click "Revoke" on an open invitation, then "Revoke the invitation". Expected: "Invitation revoked. The link does not work now." The link answers "This invitation link does not work."
7. As the admin, look at the role list. Expected: "admin" and "member" only.

### F-17 Accept an invitation

- Role: a person with an invitation link.
- Location: `<url>/invitations/<token>`.
- Must do: let a new person make an account and join, and let a person with an account join with one click.

QA steps:

1. Open a new link as a guest, for an email with no account. Expected: "Join an organization", "Join Example Inc as member with <email>.", and the fields "Your name" and "Password" with "Show the password".
2. Enter a name and a password with 12 characters or more. Click "Make the account and join". Expected: "You joined Example Inc." and the projects page.
3. Open the same link again. Expected: "This invitation link does not work. It expired, an admin revoked it, or somebody used it."
4. Invite the email of the outsider. Open the link as a guest. Expected: "An account with this email exists. Log in, then open the link again." and "Log in".
5. Log in as the outsider and open the link. Expected: "Join Example Inc". Click it. Expected: the outsider joins and sees the projects of Example Inc.
6. Log in as another user and open a link for a different email. Expected: "You are logged in with another email address. Log out, then open the link again."
7. Change one character of a link and open it. Expected: "This invitation link does not work."

---

## Keys and ingest

### F-18 Keys page: Mothtrap keys

- Role: every user can see the page. Owner and admin manage the keys.
- Location: `<url>/projects/<id>/keys`.
- Must do: show the Mothtrap URL, the Mothtrap server key and the Mothtrap browser key of the project. Show the server key as a hint only. Show a new server key value one time, after a rotate. Warn when a browser page sent the server key. Show no Sentry key and no Rollbar token. Edit, rotate, disable and enable keys. A change reaches the ingest within 5 seconds.

QA steps:

1. Open "Keys" as the owner. Expected: the title "Keys". The page has the "Mothtrap URL" with a Copy button, then the card "Server key" and the card "Browser key". The scope shows on a card only when the name does not say it.
2. Read the server key card. Expected: `mts_`, 28 dots and the last 4 characters of the key. The text "Mothtrap shows a server key one time, when it is new. Rotate this key to see a new value." The card has no Copy button and no "Reveal" button.
3. Read the browser key card. Expected: the full `mtp_` key with a Copy button, "Active", "Allowed origins: any." with "Change", the rate limit and when the key was last used. Click Copy. Expected: the clipboard holds the key.
4. Click "Rotate" on the server key. Expected: the dialog "Rotate the server key?", which says that Mothtrap shows the new key one time. Click "Rotate the key". Expected: "Key rotated. Update the SDKs that use the old value." and the box "Copy your server key now." with the full value, "Copy the server key" and "Done". Click "Done". Expected: the box goes away, and the card shows only the new hint. Reload the page. Expected: no box.
5. Send a batch to `POST /api/ingest/v1/batch` with the new server key, with no wait. Expected: `202`. After 5 seconds, send it with the old key. Expected: `403 invalid_key`.
6. Click "Rotate" on the browser key, then "Rotate the key". Expected: "Key rotated. Update the SDKs that use the old value." The card shows the new `mtp_` key in full. No one-time box shows.
7. Click "Disable" on the browser key. Expected: "Key disabled. The ingest refuses it within 5 seconds." and "Disabled". After 5 seconds, a batch with the key gets `403 key_disabled`. Click "Enable". Expected: "Key enabled." and the key works again.
8. Click "Edit" on a Mothtrap key. Change the name and set the rate limit to 5. Expected: "Key saved." The card shows "Limit: 5 events a minute." Clear the limit. Expected: "Limit of the project: 1,000 events a minute." If the project has no limit, the card says "Default limit of the project: 1,000 events a minute."
9. Send a batch with the server key and the header `Origin: https://shop.example.com`. Expected: `403 server_key_in_browser`. Reload "Keys". Expected: the server key card has the warning "This server key was used from a browser at <time>." and "Rotate it, and use the browser key in the front end." Rotate the server key. Expected: the warning goes away.
10. Look for Sentry or Rollbar text on the page. Expected: no section, no key and no endpoint URL of Sentry or Rollbar.
11. As the member, open "Keys". Expected: no edit, rotate or disable controls. The Mothtrap server key shows its hint and "Only an owner or an admin can rotate it."

### F-19 Mothtrap SDK ingest (protocol v1)

- Role: an app that uses a Mothtrap SDK, or curl.
- Location: `POST <url>/api/ingest/v1/batch`. The public doc "Ingest protocol v1" describes the request and the answers.
- Must do: accept batches of events with the server key in `Authorization: Bearer <key>`, or with the browser key in the header or in `?key=`. Group the events into issues. Answer at once, and show the issue within about 5 seconds.

QA steps:

1. Send the smallest batch of "Example with curl" in section 5 of the protocol doc with the server key. Expected: 202 with `"accepted": 1`. The issue shows in the issue list within 5 seconds.
2. Send the full example event of section 10 of the protocol doc. Expected: one issue. The issue page shows the release, the environment, the user, the tags and the breadcrumbs.
3. Send the same error 3 times, each with a new item `id`. Expected: one issue with 3 events.
4. Send the same item with the same `id` two times. Expected: 202 both times. The issue has one event, not two.
5. Send two errors with the same `fingerprint`. Expected: one issue.
6. Send a batch with the browser key in the `key` query parameter and `Content-Type: text/plain`. Expected: 202.
7. Send the server key in the `key` query parameter. Expected: `403 key_in_query`.
8. Send the server key with the header `Origin: https://shop.example.com`. Expected: `403 server_key_in_browser`.
9. Send a gzip body with `Content-Encoding: gzip`. Expected: 202.
10. Send with no key, then with a key of the wrong form. Expected: `401 missing_key`, then `401 malformed_key`. Each body is `{"error": {"code", "message", "docs"}}`.
11. Send with the key of another project, with an unknown key, and with the old value of a rotated key. Expected: `403 invalid_key` for all three, with the same message.
12. Send a body that is not JSON, a JSON body with no `items`, and a batch with 101 items. Expected: `400 invalid_json`, `400 invalid_batch` and `400 too_many_items`.
13. Send an event with a `data` object larger than 1 MiB. Expected: `422 no_item_accepted`, and the item has the code `item_too_large`. Send a body larger than 20 MiB. Expected: `413 body_too_large`.
14. Send a batch with one item of type `check_in` only. Expected: `422 no_item_accepted`, the item code `unsupported_item_type`, and the header `Mothtrap-Rate-Limits: 86400:check_in:server:unsupported`.
15. Send an `OPTIONS` preflight from a browser origin. Expected: 204 with `Access-Control-Allow-Origin: *`.
16. Send a batch to `<url>/api/ingest/v2/batch`. Expected: `404 unknown_version`.

### F-20 The removed Sentry and Rollbar routes

- Role: an app that still uses a Sentry SDK or a Rollbar SDK.
- Location: `POST <url>/api/<project id>/envelope/`, `POST <url>/api/<project id>/store/`, `POST <url>/api/1/item/`, `POST <url>/api/1/items/` and `POST <url>/api/1/deploy/`.
- Must do: v0.9.0 removed the Sentry and Rollbar routes. Each route answers the normal 404 of the app. Mothtrap stores no event from these routes.

QA steps:

1. Send a small JSON body to each route of "Location". Expected: 404 for each route.
2. Open the issue list of the project. Expected: no new issue.
3. Read each answer. Expected: no `Deprecation`, `Sunset` or `X-Sentry-Error` header.

### F-21 Rate limits

- Role: owner, admin set the limits. The SDKs get the answer.
- Location: project settings (F-31), the key edit dialog (F-18), and the ingest route.
- Must do: refuse events over the limit of the key or the project with 429 and `Retry-After`. Accept the first events of a batch that fit the limit, and refuse the others. The SDKs then wait.

QA steps:

1. Set the rate limit of the server key to 5 events each minute.
2. After 5 seconds, send 20 batches of one event fast with that key. Expected: the first batches get 202. The rest get `429 rate_limited` with `Retry-After`, `Mothtrap-Rate-Limits`, `RateLimit-Limit`, `RateLimit-Remaining` and `RateLimit-Reset`.
3. Wait 60 seconds. Send one batch of 20 events. Expected: 202 with `"accepted": 5`. The other 15 items have the code `rate_limited`.
4. Wait for the time in `Retry-After`. Send one event. Expected: 202.
5. Remove the limit. Expected: the burst gets 202.

### F-22 Personal data scrubbing (PII)

- Role: owner, admin set the rules. Every user sees the result.
- Location: project settings, "Advanced", "Personal data", and the issue page.
- Must do: remove the values of sensitive keys, cookies, the `Authorization` header, card numbers, webhook paths, tokens in text and token-like URL path parts before Mothtrap stores an event. Keep `code`, `key`, `true`, `false` and email addresses in the data of the app. The switch "Hide email addresses" is off by default. When it is on, filter each address in new events. Extra key words remove more values. The default rules do not filter a key in "Allowed keys".

QA steps:

1. Send an event with a request header `Authorization: Bearer abc`, a cookie, a body field `password` and a card number `4111 1111 1111 1111`. Expected: the issue page shows "[Filtered]" for each value.
2. In project settings, add the key word `iban`. Save. Send an event with an extra field `customer_iban`. Expected: "[Filtered]".
3. Add a key word with a space, for example `my key`. Expected: "A PII key word can have letters, numbers, "_", "-" and "." only."
4. Turn off "Use the default rules". Save. Send step 1 again. Report what the issue page shows.
5. Turn on "Use the default rules". Send an event with the extra fields `session_kind: refresh` and `token: abc`. Expected: "[Filtered]" for the two values.
6. In "Allowed keys", add `session_kind`. Save. Send step 5 again. Expected: `session_kind` shows "refresh", and `token` shows "[Filtered]".

---

## Issues

### F-23 Issue list

- Role: every user of the organization.
- Location: `<url>/projects/<id>/issues`.
- Must do: list the issues of the project with status tabs, filters, search, sort and pages. The URL keeps the filters.

QA steps:

1. Open "Issues" of "Storefront". Expected: "Issues", the tabs "Unresolved" (default), "Resolved", "Muted" and "All", the search field, the filters "Level", "Environment", "Release", "Last seen" and "Assignee", and "Sort by".
2. Read a row. Expected: a checkbox, the message, the short class name and the place of the error, a level badge, a 24-hour chart, the events, the users, "Last seen" and the assignee. A regression has a "Regression" badge.
3. Click each tab. Expected: the counts on the tabs match the rows.
4. Type part of a title in the search field. Expected: the list changes after a short pause, with only the matching issues.
5. Select "Level: error", then "Environment: production", then a release. Expected: each filter narrows the list. The URL holds each filter.
6. Copy the URL, open it in a new tab. Expected: the same filters and the same list.
7. Sort by "Events". Expected: the issue with the most events is first.
8. Set filters that match nothing. Expected: "No issue matches these filters." and "Clear the filters". Click it. Expected: the full list.
9. Send 60 events with 60 different messages to one project. Open its issue list. Expected: "1-50 of N", "Previous" and "Next". "Next" opens the next page.
10. Open the "Unresolved" tab of "Other API". Expected: "No errors yet." and "Open the setup guide".
11. Put a bad value in the URL, for example `?status=closed`. Report what the list shows.
12. Type `browser:Chrome` in the search field and press Enter. Expected: only the issues with that tag value, and a chip with a remove button.
13. Type `user:` and the id, the username or the email of a user that an event has. Press Enter. Expected: only the errors of that user.
14. Type `url:` and the start of a path, for example `url:/checkout`. Press Enter. Expected: only the errors with that path. A full URL gives the same result, because the search does not read the domain or the query.
15. Select "Assignee: Assigned to me", then "Nobody", then a member. Expected: each choice shows the matching issues.
16. Select "Last seen: Last hour", then a custom range. Expected: the list has only the issues with an event in that time.
17. Press `/`. Expected: the focus moves to the search field.
18. Search for a user that no event has. Expected: a message that tells why the list is empty and what to do.
19. Keep the list open and send one event. Expected: in about 15 seconds, a button says "1 new event. Show it". The list does not change before you click it.

### F-24 Bulk actions and Undo

- Role: every user of the organization.
- Location: the issue list.
- Must do: select issues and resolve, mute, unresolve, assign or delete them in one action.

QA steps:

1. Select 3 issues in the "Unresolved" tab. Expected: a bar with "Resolve 3 issues", "Mute", "Assign" and an X button with the name "Clear the selection". An owner or an admin also sees a delete menu. In the other tabs, the bar has "Unresolve 3 issues", or "Unmute 3 issues" in the "Muted" tab.
2. Click "Resolve". Expected: "3 issues resolved." The issues leave the "Unresolved" tab and show in "Resolved".
3. Select the header checkbox. Expected: all issues of the page are selected.
4. Select 2 issues and assign them to Ben. Expected: "2 issues assigned." The rows show Ben.
5. Select the same 2 issues and select "Nobody". Expected: "Assignee removed from 2 issues."
6. Change a filter while issues are selected. Expected: the selection clears.
7. After a bulk action, the toast has "Undo". Click it. Expected: the issues go back to their earlier state.

### F-25 Issue page

- Role: every user of the organization.
- Location: `<url>/projects/<id>/issues/<issue id>`. `?event=<event id>` opens one event.
- Must do: show the latest event of the issue with its stack trace, breadcrumbs, request, user, contexts and tags, and let the user move between events.

QA steps:

1. Open a Laravel issue of "Storefront". Expected: the short id, the level and status badges, the message as the title, and the short class name with the place of the error. The full class name is in the stack trace. The column on the right has "Events", "Users", "First seen" and "Last seen" with the releases. At 1280 x 800, the error line is visible with no scroll.
2. Read the line above the stack trace. Expected: the user, the environment, the release and the URL or the job, each one only if the event has it. Then the local time of the event with its seconds, and the links "Oldest event", "Older event", "Newer event" and "Latest event".
3. Click "Older event". Expected: the URL gets `?event=<id>`, and the page shows the older event. At the oldest event, "Older event" is disabled.
4. Read the stack trace. Expected: "App frames" by default, with "All frames" to show library frames. The newest app frame is open with its source lines and the error line marked. A long error line wraps. On a screen below 1280 px, one line above the trace has the events, the users and "first seen", and the column with the counts comes after "Raw event".
5. Click another frame. Expected: its source context and "Local variables" open.
6. Open an issue with a chained exception. Expected: "Exception chain (N)" and "The exception above was caused by:".
7. Read "Breadcrumbs". Expected: the last 12, with "Show all N". Each crumb has a category, a time, an offset and a "Data" toggle.
8. Read "Request", "Job", "Event context" and "Raw event". Expected: the values of the event, each one time. "Raw event" has the event ID with a copy button, the size, the SDK and the source. Scrubbed values show "[Filtered]".
9. Read the chart "Events over time". Expected: the toggles "24 hours" and "14 days", with the total of the selected range next to them.
10. Read "Tags". Expected: the top values of each tag with a percentage, also for the environment and the release. For an issue with more than 5,000 events, the heading says "Newest 5,000 events".
11. Open `?event=00000000000000000000000000000000`. Expected: the issue page with its newest event and the notice "The event of this link is deleted. This is the newest event." Open `?event=abc`. Expected: 404.
12. Open "Ticket" next to "Assign". Expected: one item for each connected tracker and "Link a ticket". With no integration, an admin sees "Connect a ticket tracker" and "Link a ticket", and a member sees only "Link a ticket". Link the URL "https://example.com/1". Expected: the dialog stays open with the URL and an error.
13. Open an issue with a minified frame. Expected: "Minified code. Upload source maps to see the file and line." with the command, a copy button and a link to the client CLI. If the event has no release, the text says that source maps cannot apply to it. Upload the source maps and send the error again. Expected: the source lines and no such text.
14. Open an issue from the issue list. Expected: the buttons "Previous issue" and "Next issue", in the order of the list. Press `j` and `k`. Expected: the next and the previous issue. At the end of the list, `j` says "Last issue of this page." and `k` says "First issue of this page." Press `e`, `m` and `a`. Expected: resolve, mute and the "Assign" menu. Press `?` or click the keyboard button. Expected: a dialog with the shortcuts. Open an issue from a link outside the list. Expected: no "Next issue" button.

### F-26 Issue states: resolve, resolve in the next release, mute, unresolve

- Role: every user of the organization.
- Location: the actions in the header of the issue page.
- Must do: change the state of the issue, show it at once, and write it in "Activity". A new event on a resolved issue reopens it as a regression.

QA steps:

1. On an unresolved issue, click "Resolve". Expected: "MOTH-<id> resolved." The badge shows "Resolved", and the button becomes "Unresolve". "Activity" shows "resolved the issue".
2. Click "Unresolve". Expected: "MOTH-<id> unresolved." and the state "Unresolved".
3. Open the chevron "More resolve options" and click "Resolve in the next release". Expected: "MOTH-<id> resolved in <release>." An event of the same release does not reopen it. An event of a newer release reopens it.
4. Open an issue with no release. Expected: "Resolve in the next release" is disabled with "The issue has no release."
5. Click "Mute". Expected: "MOTH-<id> muted. It comes back if it gets worse." and "until it gets worse: <number> events in one hour". The number is 10 times the busiest hour, and at least 50. The button becomes "Unmute". Click it, open "More mute options" and click "For 1 hour". Expected: "until <time>". After that time, the issue is "Unresolved", and the rules "A resolved issue comes back" send one alert.
6. Open "More mute options" and click "Until a date…". Enter a date in the past and click "Mute". Expected: an error that the date must be in the future.
7. Enter a date in the future. Expected: "MOTH-<id> muted." with that time.
8. Open "More mute options" and click "Until I unmute it". Expected: "until you unmute it".
9. Resolve an issue. Send a new event for the same error with no release. Expected: the issue is "Unresolved" again with the badge "Regression".
10. Mute an issue. Send a new event for it. Expected: the count goes up, and the issue stays muted.
11. Mute an issue with "Mute". Send its number of events in one hour. Expected: the issue is "Unresolved" again. The header says "It came back because it is <number> times more frequent". The rules "A resolved issue comes back" send one alert with the same reason.
12. Open "More mute options" and click "Until more events…". Enter 20. Send 20 events. Expected: the issue comes back after the last one.

### F-26a Delete an issue, and discard an error

- Role: admin or owner. A member does not see the button.
- Location: the "Delete" menu on the issue page and in the bulk bar. The issue list links to "Discarded errors". The project settings link to it too.
- Must do: remove an issue with its data after a confirm step, and stop the storage of an error that nobody wants to see.

QA steps:

1. Click "Delete", then "Delete…". Expected: a dialog that names the issue and the number of its events. The focus is on "Cancel".
2. Confirm. Expected: the issue list with "Issue deleted." and with the filters that it had before. Click Back in the browser. Expected: the deleted issue does not show. The issue is not in the list, the search, the REST API or the MCP tools. Its URL answers 404.
3. Send the same error. Expected: a new issue with one event.
4. Click "Delete", then "Delete and discard…". Expected: the dialog says that the title and the culprit stay on the page of the discarded errors. Confirm. Expected: the issue list says "1 discarded error is not in this list." Send the same error 3 times. Expected: no new issue and no alert.
5. Click "1 discarded error". Expected: the error with 3 events, the time of the last one and your name.
6. Click "Stop the discard". Expected: the row goes away. Send the error again. Expected: a new issue.
7. Select 2 issues in the list and delete them. Expected: "2 issues deleted."
8. Open the list in 2 tabs. Delete an issue in the first tab, then delete the same issue in the second tab. Expected: a red toast, "Nothing changed. This issue was already deleted."
9. Delete each issue of a project. Expected: the list says "No issues." and "Each issue of this project was deleted." The menu does not have "Setup guide".

### F-27 Assign an issue

- Role: every user of the organization.
- Location: the "Assign" control on the issue page and in the bulk bar.
- Must do: give the issue to a member who can see the project or remove the assignee.

QA steps:

1. Click "Assign" and select Ben. Expected: "MOTH-<id> assigned." The button shows "Ben Example". "Activity" shows "assigned the issue to Ben Example".
2. Open "Assign" again. Expected: a check next to Ben, and "Remove the assignee".
3. Click "Remove the assignee". Expected: "Assignee removed from MOTH-<id>."
4. Open the issue list. Expected: the assignee column matches.

### F-28 Comments and activity

- Role: every user of the organization.
- Location: the "Activity" panel of the issue page.
- Must do: add comments and show the history of the issue, newest first.

QA steps:

1. Look at the "Comment" button with an empty box. Expected: the button is disabled.
2. Type a comment and click "Comment". Expected: the comment shows at the top of "Activity" with your name and the time. The box clears.
3. Type a comment and press Ctrl+Enter. Expected: the comment is sent.
4. Type only spaces. Expected: the comment is not sent, or the app shows "The comment must have 1 to 10,000 characters."
5. Paste 10,001 characters. Expected: the box stops at 10,000, or the app shows an error.
6. Type `<b>bold</b> <script>alert(1)</script>`. Expected: the text shows as plain text. No script runs.

### F-29 Releases

- Role: every user of the organization.
- Location: `<url>/projects/<id>/releases`.
- Must do: list each release that the SDKs sent, with its first and last event, the events and the new issues.

QA steps:

1. Open "Releases" of "Storefront". Expected: `2026.12.1`, `2026.12.0`, `2026.11.5` and `2026.11.4`, newest first, with "First event", "Last event", "Events" and "New issues".
2. Click a version. Expected: the issue list with that release filter and the "All" tab.
3. Send an event with a new release `2026.12.2`. Expected: the release shows at the top.
4. Open "Releases" of "Other API". Expected: "No releases yet." with an explanation of the SDK release option.

### F-30 Environments

- Role: every user can see them. Owner and admin hide or show them.
- Location: project settings, panel "Environments".
- Must do: list the environments that the SDKs sent. A hidden environment is not in the issue filters. Its events stay.

QA steps:

1. Open "Settings" of "Storefront". Expected: `production` and `staging` with "Hide".
2. Click "Hide" on `staging`. Expected: `staging` shows struck through, and the button is "Show".
3. Open the issue list. Expected: the "Environment" filter has no `staging`.
4. Click "Show". Expected: `staging` is back in the filter.
5. Send an event with a new environment `qa`. Expected: `qa` shows in the panel and in the filter.

### F-31 Project settings and delete a project

- Role: every user can see them. Owner and admin change them.
- Location: `<url>/projects/<id>/settings`.
- Must do: change the name, the platform, the event retention, the rate limit and the PII rules. Delete the project after a typed confirmation.

QA steps:

1. Open "Settings". Expected: "Project settings" with "Name", "Repository", "Who can see this project", "Environments", "Discarded errors", a closed part "Advanced" and "Delete the project". The line below "Advanced" gives the present retention, limits and PII rules. If the project has allowed keys, the line names them, for example "Not hidden: password, token." Open it. Expected: these settings, the platform and the project id.
2. Look at "Save the name" and "Save the advanced settings" before a change. Expected: disabled.
3. Set "Event retention (days)" to 0, then to 3651. Expected: an error for each value.
4. Set the retention to 30 and the rate limit to 500. Click "Save the advanced settings". Expected: "Project settings saved." The values stay after a reload.
5. Clear the rate limit. Save. Expected: the field shows "1,000 (default)", and the line below "Advanced" says "At most 1,000 events each minute." With `MOTHTRAP_DEFAULT_RATE_LIMIT=0`, they say "No limit" and "No rate limit."
6. Click "Delete the project". Expected: a dialog that asks you to type the project name. "Delete the project" is disabled until the name matches.
7. Type the name and click "Delete the project". Expected: "Project <name> deleted." and the projects page. The keys of the project get `403 invalid_key` from the ingest.
8. As the member, open "Settings". Expected: disabled fields and "Only an admin or an owner can change these settings." No delete section.

---

## Alerts

### F-32 Alert rules

- Role: every user can see them. Owner and admin manage them.
- Location: `<url>/projects/<id>/alerts`.
- Must do: send a notification to the selected channels when a new issue starts, when a resolved issue comes back, or when an issue gets many events in a time window. A rule with a level also sends an alert when an issue gets worse and reaches that level. A threshold rule sends one alert for each issue in its cooldown. A muted issue sends no alert.

QA steps:

1. Open "Alerts" of "Storefront". Expected: "Alerts" with 3 rules. Each card shows the name, "Active" or "Paused", a description, the channels, and the last alert.
2. Click "New rule". Expected: a dialog with "Name", "Send when" ("A new issue", "A resolved issue comes back", "An issue gets many events"), "Environment", "Level" and "Channels". All active channels are checked.
3. Select "An issue gets many events". Expected: the fields "Events", "In minutes" and "Cooldown (minutes)" show. The text below the cooldown says that it applies to each issue.
4. Set "Events" to 0. Expected: an error.
5. Create a rule "QA threshold" with 3 events in 10 minutes for "On-call email". Expected: "Alert rule created."
6. Click "Pause". Expected: the badge "Paused". Click "Resume". Expected: "Active".
7. Click "Delete". Expected: the dialog "Delete the rule <name>?". Click "Delete the rule". Expected: "Alert rule deleted."
8. Uncheck all channels and save. Expected: the card shows "No channel. This rule sends nothing." The top of the page shows "No one gets the alerts of the rule <name> in Storefront." and the channels of the organization, each with its projects ("Used by Storefront" or "Not used yet") and "Use <channel>". Click one. Expected: the rule has the channel, and the message is "Storefront now sends its alerts to <channel>.", or it names the rules. Pause the channel on the page "Channels". Expected: the alert rules show "<channel> is paused. Turn it on in Channels, or choose another channel."

### F-33 Notification channels

- Role: every user can see them. Owner and admin manage them.
- Location: `<url>/channels`.
- Must do: keep the places where alerts go: email, Slack, Microsoft Teams, Google Chat, Discord, Telegram, PagerDuty and a signed webhook. Test each channel and report what really happened.

QA steps:

1. Open "Channels". Expected: "Channels" with "Add a channel", the 3 demo channels, and the warning "Email is not set up, so email alerts are not sent." with the link "Set up email". The card of a webhook or chat channel with a URL shows only the host of its URL, for example `https://hooks.slack.com/…`, because the path is a secret.
2. Click "Add a channel". Expected: the type is "Slack", because this server does not send email. Select "Email". Enter `alerts@example.com`. Click "Add the channel". Expected: a warning that the channel gets no alerts, because this server does not send email. The card has "Add to all alert rules".
3. Click "Send a test" on the email channel. Expected: "Test email logged, not sent. Set MAIL_MAILER to a mailer that sends email." The email is in the container log.
4. Click "Add a channel" and select "Slack". Enter `https://example.com/hook`. Expected: "The URL must start with https://hooks.slack.com/."
5. Click "Add a channel" and select "Discord". Enter a Slack URL. Expected: "The URL must start with https://discord.com/api/webhooks/."
6. Click "Add a channel" and select "Webhook". Enter `http://127.0.0.1:8080/hook`, then `http://169.254.169.254/latest`. Expected: an error that the URL must not point to a private, loopback, link-local or metadata address.
7. Create a webhook to a public test address. Expected: the box "Copy the signing secret now" with a value that starts with `whsec_`. Click "Done". The secret is not shown again.
8. Click "Send a test" on "#errors on Slack". Expected: an error toast that names the cause. The card shows "The last send failed <time>: <error>".
9. Click "Edit" on a webhook. Expected: the URL field is empty with the badge "Set" and "A value is set. It stays hidden. Leave the field empty to keep it." Save with the field empty. Expected: "Channel saved." The URL did not change.
10. Uncheck "Send alerts to this channel". Expected: the badge "Paused".
11. Click "Delete". Expected: a dialog that says that the rules stay. Confirm. Expected: "Channel deleted."
12. Click "Send a test" 11 times in one minute. Expected: a clear message about the limit.
13. Add a Telegram channel. Enter the bot token `abc` and the chat ID `channel`. Expected: an error under each field. Enter a real bot token and chat ID, then click "Send a test". Expected: "Test notification delivered to <name>." and a message in the chat. Edit the channel. Expected: the bot token field is empty with "Set".
14. Click "Add a channel" and select "Microsoft Teams". Enter `https://contoso.webhook.office.com/webhookb2/a/b`. Expected: an error that Microsoft retired this type of webhook, with the steps to make a workflow. Enter `https://evil-logic.azure.com.example.com/x`. Expected: an error that the URL must be the webhook URL of a Teams workflow.
15. Enter the URL of a real workflow, then click "Send a test". Expected: a message that Microsoft Teams accepted the test, and that you must look for the message in Teams.
16. Click "Add a channel" and select "Google Chat". Enter `https://chat.google.com/room/AAAA`. Expected: "The URL must start with https://chat.googleapis.com/v1/spaces/." Enter the link of a real webhook, then click "Send a test". Expected: "Test notification delivered to <name>." and a card in the space.
17. Add a PagerDuty channel. Expected: the service region is "US". Enter the integration key `abc`. Expected: an error that the key must have 32 characters. Enter `0123456789abcdef0123456789abcdef`. Expected: the card shows only `events.pagerduty.com`. Click "Send a test". Expected: a question that says that PagerDuty can notify the person on call. Click "Cancel". Expected: no test goes out.
18. With a real PagerDuty key, click "Send a test", then "Send the test". Expected: one incident in PagerDuty that is resolved. Send an event with a new error to a project whose rule uses the channel. Expected: one open incident with a link to the issue. Resolve the issue in Mothtrap. Expected: the incident is resolved in less than 1 minute.
19. Click "Delete" on the PagerDuty channel. Expected: the dialog says that its open incidents stay open in PagerDuty.

### F-34 Alert delivery

- Role: the people who get the alerts.
- Location: the channels of the rule. On a council instance, the email goes to the container log.
- Must do: send one alert for each new issue, for each regression, for each issue that gets worse and reaches the level of a rule, and for each threshold match. Each alert has a link to the issue. An alert for an issue that gets worse opens the event that raised the level. The tenth alert of a rule at its limit says so, with a link to the issue list.

QA steps:

1. Make sure that the "New issues" rule of a project has the channel "On-call email".
2. Send an event with a new error. Expected: within about 1 minute, the log has an email to `oncall@example.com` with the issue title and a link to the issue.
3. Resolve the issue. Send the same error again. Expected: with a rule for "A resolved issue comes back", an alert email for the regression.
4. Mute an issue and send events for it. Expected: no alert.
5. Read the email text. Expected: plain text, no Markdown escape characters, and a link that opens the issue.

---

## Tokens, API, MCP and CLI

### F-35 API tokens

- Role: a user of the instance makes the tokens of the user in the dashboard. The operator can make a token for any user on the server.
- Location: `<url>/settings/tokens` (**Account**, then **API tokens**). The CLI `token:create`, `token:list` and `token:revoke`.
- Must do: make a bearer token for one user with a list of abilities and an optional expiry. Show the token value one time. A revoked token stops at once. The dashboard page shows and revokes only the tokens of the user, and refuses `instance_admin`.

QA steps:

1. Run `<cli> token:create --user=ana@example.com --name=qa --json`. Expected: one JSON object with the token value, the abilities and `expires_at`.
2. Run `<cli> token:create --user=cleo@example.com --name=qa-read --abilities=issues:read --expires=1d --json`. Expected: a token with one ability and an expiry.
3. Run `<cli> token:list --json`. Expected: the tokens with no values.
4. Run `<cli> token:revoke <id> --json`. Then call the API with that token. Expected: 401.
5. Run `token:create` with an unknown ability. Expected: exit code 2 and a clear error.
6. As cleo, open `<url>/settings/tokens`. Expected: "Confirm your password" first, then the page with only the tokens of cleo and no token value.
7. Create a token with the name `qa-page` and the default expiry. Expected: a banner with the value and a copy button, and an expiry 90 days later. Reload the page. Expected: no value.
8. Click **Revoke token** for `qa-page`. Then call the API with that token. Expected: 401.
9. As cleo, send `DELETE /settings/tokens/<id>` for a token of ana. Expected: 404.

### F-45 AI agents page

- Role: each user, also a member with the lowest role.
- Location: `<url>/settings/agents` (**Account**, then **AI agents (MCP)**). The user menu, **Integrations**, the API tokens page and the setup guide of a project with an event have a link to it.
- Must do: connect Claude Code, Codex, Cursor or another agent to all the projects of the user. Each agent has its own token. Show the token one time. Show when the agent uses it.

QA steps:

1. As cleo, open the page. Expected: "Confirm your password" first, then the page with no token value.
2. Choose each agent. Expected: step 2 and step 3 change. Each command has the URL of the instance and no token. Step 2 has no copy button.
3. Click **Make a token for Claude Code**. Expected: step 2 has the token. The abilities are `issues:read`, `issues:write`, `projects:read` and `releases:read`, and the expiry is 90 days.
4. Call `/mcp` with the token. Expected: in about 3 seconds, the page says "Connected", with no reload.
5. Choose Codex. Make a token and wait for one minute. Expected: the page says what to do. After five minutes, it stops its checks and shows **Check again**.
6. Reload the page. Expected: no token value. "Your agents" shows the token and its last use.

### F-36 REST API

- Role: a developer with a token.
- Location: `<url>/api/v1/`. The public OpenAPI file describes each route.
- Must do: read projects, issues, events, releases and comments. Change the state and the assignee of an issue. Add comments. Every list uses the same page shape with a cursor.

QA steps:

1. Call `GET /api/v1/projects` with no token. Expected: 401 `{"message":"Unauthenticated."}`.
2. Call it with the owner token. Expected: 200 with `data` and `meta`. Only the projects of Example Inc.
3. Call `GET /api/v1/projects/<id>/issues?per_page=2`. Follow `meta.next_cursor` to the end. Expected: no repeat and no gap. The last page has `next_cursor: null`.
4. Use `per_page=0` and `per_page=1000`. Expected: the documented limits apply (1 to 100).
5. Change one character of a cursor. Expected: 422 with a message about the cursor.
6. Use `status=closed` and `sort=size`. Expected: 422 that names the field.
7. Call `PATCH /api/v1/issues/<id>` with `{"status":"resolved"}`. Expected: 200 with the issue. Send it again. Expected: 200 and the same state.
8. Send `{"status":"muted","muted_until":"2020-01-01T00:00:00Z"}`. Expected: 422 for the date in the past.
9. Send `{}`. Expected: 422 "Send status, assignee_id, or both."
10. Assign the issue to the outsider id. Expected: 422 "The assignee must be a member who can open the project."
11. Call `POST /api/v1/issues/<id>/comments` with a body. Expected: 201. Read `GET /api/v1/issues/<id>/comments`. Expected: the comment.
12. Use the read-only token for a PATCH. Expected: 403 "This token does not have the issues:write ability." Use the token of step 1 of F-35 for `DELETE /api/v1/issues/<id>`. Expected: 403 "This token does not have the issues:delete ability."
13. Use the owner token on the project of "Other Corp". Expected: 404, the same as an id that does not exist.
14. Send more than 300 requests in one minute. Expected: 429 with `Retry-After`.
15. Compare each response with the OpenAPI file. Expected: the same fields, types and status codes.

### F-37 Product MCP server

- Role: an AI agent with a token.
- Location: `<url>/mcp` (Streamable HTTP, bearer token). `<url>/llms.txt` and `<url>/skill.md` give the connect command.
- Must do: let an agent list projects, issues, events and releases, read an issue with its stack trace, and resolve, unresolve, mute, assign or comment on an issue.

QA steps:

1. Run `<cli> mcp:connect --client=claude`. Expected: the two lines of the README, with `--scope user`. The token is not in the second line.
2. Call `initialize`, then `tools/list`, with the owner token. Expected: the tools `list-projects`, `get-project`, `create-alert-rule`, `list-issues`, `get-issue`, `list-events`, `get-event`, `resolve-issue`, `unresolve-issue`, `mute-issue`, `assign-issue`, `comment-issue`, `list-releases` and `list-deploys`.
3. Call `tools/list` with the read-only token. Expected: no write tools. Call `resolve-issue` with this token. Expected: `missing_ability`, and the issue does not change.
4. Call `get-issue` for a Storefront issue. Expected: the issue, its latest event and the in-app frames, in at most 24,000 characters. Call it again with `section: exceptions`. Expected: all the frames with their variables, in parts.
5. Call `resolve-issue`. Expected: the issue is resolved in the dashboard.
6. Call `mute-issue` with `for_hours: 0`. Expected: an error with a code, a message and a fix.
7. Call `get-issue` for an issue of "Other Corp". Expected: `issue_not_found`.
8. Call `/mcp` with no token. Expected: 401.
9. Call `list-issues` with no `project`. Expected: the unresolved issues of all the projects of the user, the most recent first, and each issue has its `project`. No issue of "Other Corp" is in the list.

### F-38 Instance-admin MCP server

- Role: the operator of the server.
- Location: `<cli>`, then `mcp:start mothtrap-admin` over stdio. The HTTP route exists only if the operator turns it on.
- Must do: give the status, the doctor, the users, the tokens, the projects, the queue and the ingest health. A tool that changes data first returns a preview and changes nothing until `confirm: true`.

QA steps:

1. Start the server with `<cli> mcp:start mothtrap-admin`. Send `initialize` and `tools/list` over stdin. Expected: the admin tools.
2. Call `get-instance-status`. Expected: the same data as `status --json`.
3. Call `invite-user` with `qa.admin@example.com` and no `confirm`. Expected: a preview with "Nothing changed." No invitation exists.
4. Call it again with `confirm: true`. Expected: an invitation link that works for 7 days.
5. Call `create-api-token` with `confirm: true`. Expected: a token value one time.
6. Open `<url>/mcp/admin`. Expected: 404 when the operator did not turn it on.

### F-39 CLI commands

- Role: the operator of the server, or an agent with a shell on it.
- Location: `<cli> <command>`.
- Must do: each command accepts `--json` and then prints one JSON object with `ok`, `command`, `schema`, `data` and `errors`. The exit code is 0 for success, 1 for a failure, 2 for bad input and 3 for a conflict.

QA steps:

1. Run `status`, then `status --json`. Expected: readable text, then valid JSON with the version, the database, the queue and the ingest health.
2. Run `doctor --json`. Expected: checks with `ok`, `warn` or `fail`, and a fix for each problem. On a new instance with no email channel, `mail` is `ok`. In the first 2 minutes after the start, the heartbeats are `ok`.
3. Run `project:list --json` and `project:keys example-demo/storefront --json`. Expected: the projects, and the Mothtrap URL, the hint of the server key and the browser key of Storefront. The JSON has no `dsn` and no `rollbar` field. `project:keys` lists only Mothtrap keys.
4. Run `project:keys no-such-project --json`. Expected: exit code 2 and the error code `project_not_found`.
5. Run `project:create --name="CLI project" --json`. Expected: a new project with its Mothtrap server key and browser key, and no `dsn` field. A second `project:keys` of the project shows only the hint of the server key. Run it with `--legacy-keys`. Expected: exit code 2, because the option does not exist.
6. Run `user:list --json`. Expected: the users.
7. Run `user:password cleo@example.com --json`. Expected: a reset link that works for 60 minutes. No password in the output. Run `user:sso cleo@example.com --json` with single sign-on off. Expected: exit code 2 and the error code `single_sign_on_off`.
8. Run `demo --json` a second time. Expected: exit code 3 and the error code `demo_exists`.
9. Run `setup-url --json` on a seeded instance. Expected: `setup_needed: false`.
10. Run each command with `--help`. Expected: the options match the README.

### F-40 Agent docs

- Role: an AI agent or a developer.
- Location: `<url>/llms.txt` and `<url>/skill.md`.
- Must do: describe how to send errors, how to connect an agent, the REST API, the MCP tools and the commands, with the URL of this instance.

QA steps:

1. Open `<url>/llms.txt`. Expected: plain text with the Mothtrap URL, the ingest route `/api/ingest/v1/batch`, the MCP URL and the connect command, all with this instance URL. No DSN form and no Rollbar URL.
2. Open `<url>/skill.md`. Expected: Markdown with front matter `name: mothtrap`, the connect line and the tool list.
3. Follow each instruction in these files. Expected: each one works.

### F-41 Health routes

- Role: the operator and the monitoring system.
- Location: `<url>/up` and `<url>/healthz`.
- Must do: answer 200 when the app and the ingest work.

QA steps:

1. Call `<url>/up`. Expected: 200.
2. Call `<url>/healthz`. Expected: 200 `{"status":"ok"}`.
3. Compare the answers with the public doc `docs/ingest-health.md`. Expected: the documented fields for a remote caller.

### F-42 The limit for each issue

- Role: every user sees the counts. Owner and admin change the limit.
- Location: the ingest route, the issue page, the issue list, and the field "Limit for each issue" of the project settings.
- Must do: keep the details of the first events of an issue in each minute and only count the others, so a loop does not use the rate limit of the project. The default limit is 100 events for each issue in one minute.

QA steps:

1. Send 500 events of one error and 10 different errors to one project in one minute. Expected: each answer is 202 with all the items `accepted`.
2. Open the issue list after 5 seconds. Expected: 11 issues. The issue of the loop has 500 events, and its users show "at least".
3. Open the issue of the loop. Expected: "This issue is sampled." with the count of the events that have no details, and "at least" before the users.
4. Send one batch two times with the same event ids. Expected: the event count changes one time.
5. Clear "Limit for each issue" on the settings page and save. Send the loop again. Expected: each event has its details.

### F-43 The notice for lost events

- Role: every user. Only an owner or an admin sees the link to change a limit.
- Location: the top of the issue list.
- Must do: say how many events the server refused or dropped in the last 24 hours, when the last one came, why, and what to do.

QA steps:

1. Set the rate limit of a project to 10. Send 50 different errors in one minute. Expected: the issue list shows "Mothtrap refused at least 40 events in the last 24 hours.", the time of the last one, the reason, and "Open the project settings".
2. Keep the list open and send 50 more errors. Expected: the count of the notice changes with no reload of the page.
3. Open the list as a member. Expected: the notice has no link, and it says "Ask an admin to change a limit."
4. Open a project with no lost event. Expected: no notice.

### F-44 One message for an alert storm

- Role: the persons who get the alerts.
- Location: the channels of an alert rule.
- Must do: send the first 10 alerts of a rule in 5 minutes one by one, then one message for the others. The events of the browser keys and of the server keys have separate counts. The alerts of issues that come back have the same limit.

QA steps:

1. Make a rule "A new issue" with a channel. Send 50 different errors with a server key in one minute. Expected: 10 alerts.
2. Wait for 6 minutes. Expected: one message "40 more alerts in <project>" with the name of the rule, at most 5 issues with their level and link, and "Open the issue list".
3. Open the link to the issue list. Expected: the newest issues are first, with the environment of the rule.
4. Send 50 different errors with a browser key, then one new error with a server key. Expected: the error of the server key sends its own alert.
5. Resolve 15 issues and send their errors again. Expected: 10 alerts of the rule "Regressions". After 6 minutes, one message "5 more alerts in <project>" with a link to the issue list.

---

## Planned features

These features are planned. If the build does not have them, write them in "Not tested" with the reason "not in this build".

| Id | Feature | Expected behavior |
| --- | --- | --- |
| P-01 | Undo after a bulk action or a state change | The toast has "Undo". It puts the issues back to their earlier state with one request. |
| P-02 | Tag search | The issue search accepts `key:value`, for example `browser:Chrome`. |
| P-03 | Live issue list | The issue list shows new issues and new counts with no reload. Keyboard shortcuts move between issues. |
| P-04 | API docs page | A page in the app that documents the REST API. |
