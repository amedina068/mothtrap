# Shortcut

This guide connects Mothtrap to Shortcut. Then a member creates a Shortcut story from a Mothtrap issue, or links a story that exists.

Mothtrap uses one Shortcut API token for each organization.

## The API token

A Shortcut API token acts as the person who made it. Shortcut shows that person as the requester of each story. If Shortcut refuses the token later, Mothtrap creates no stories. Then an admin pastes a new token.

To make a token:

1. In Shortcut, open **Settings**, then **API Tokens** (`https://app.shortcut.com/settings/account/api-tokens`).
2. Make a token. Copy it.

A token gives full access to the Shortcut account of that person. Mothtrap stores the token encrypted with `APP_KEY`. No page, log line, prop or API answer shows the token. The Integrations page shows only the workspace name and the last 4 characters of the token.

## Connect Shortcut

Only an owner or an admin of the organization can connect Shortcut.

1. In Mothtrap, open **Integrations**.
2. Paste the token in **Shortcut API token**.
3. Click **Connect Shortcut**.
4. In **Team of new stories**, pick the team.
5. Click **Save Shortcut settings**.

If the workspace has only one team, Mothtrap picks it. With more teams, a new story has no team until you pick one.

Mothtrap reads the member, the teams and the workflows of the token. If Shortcut refuses the token, Mothtrap saves nothing and shows "Shortcut refused the token."

To change the token, paste a new token in **New Shortcut API token (optional)**, then click **Save Shortcut settings**. If the field is empty, Mothtrap keeps the stored token. To remove the connection, click **Remove Shortcut**. The stories stay in Shortcut, and their links stay on the issues.

## Create a story

1. On the issue page, open the menu **Ticket**. Then click **Create a Shortcut story**.
2. Read the title and the body. If necessary, change them.
3. Click **Create ticket**.

Mothtrap creates a story of the type "bug". The issue page shows the story as a link, for example `sc-42`.

- The story starts in the default state of the workflow of the team. With no team, it uses the default workflow of the workspace.
- The story has the URL of the Mothtrap issue as an external link.
- The body has the link to the issue, the short id, the error, the culprit, the counts and the app frames. It has no user data, no request headers, no local variables and no breadcrumbs.
- An error message can hold personal data. Read the body before you send it.
- Each member can create a ticket, at most 10 each minute.
- Mothtrap calls only `https://api.app.shortcut.com`. Each call stops after 10 seconds.

If the create fails, Mothtrap saves nothing and shows the reason:

| Text | Action |
|---|---|
| "Shortcut refused the token (401). Ask an admin to reconnect Shortcut on the Integrations page." | An admin pastes a new token. |
| "Shortcut limits the requests of this token (429). Try again later." | Wait, then try again. Shortcut permits 200 requests each minute. |
| "Shortcut did not answer in 10 seconds." | Look for the story in Shortcut first. If it is not there, try again. |
| "Shortcut did not accept the story (422). Ask an admin to save the Shortcut settings again on the Integrations page." | The team or the workflow changed in Shortcut. An admin clicks **Save Shortcut settings**, and Mothtrap reads the teams and the workflows again. |

## Link a story

To save the URL of a story that exists, open the menu **Ticket** and click **Link a ticket**. Paste the URL, for example `https://app.shortcut.com/acme/story/42`. A slug after the number is optional. A link calls no Shortcut API, so it works with no token.

**Unlink** removes the link in Mothtrap only. The story stays in Shortcut.

If a person completes the story, the Mothtrap issue does not change. Resolve the issue in Mothtrap.

The REST API and the MCP `get-issue` tool give the tickets in the `tickets` field.

## Reconnect Shortcut

If Shortcut refuses the token later, Mothtrap saves the error on the connection.

- Admins see **Reconnect Shortcut** in the **Ticket** menu and on the Integrations page.
- Members do not see the Shortcut item until an admin saves a token that Shortcut accepts.

To reconnect Shortcut:

1. Make a new API token in Shortcut.
2. Open **Integrations**.
3. Paste the token in **New Shortcut API token (optional)**.
4. Click **Save Shortcut settings**.

## See also

- [Linear](linear.md): Linear tickets.
- [Jira](jira.md): Jira issues.
- [GitHub](github.md): code links, suspect commits, GitHub tickets and resolve by commit.
- [SECURITY.md](../../SECURITY.md): how Mothtrap stores the token.
