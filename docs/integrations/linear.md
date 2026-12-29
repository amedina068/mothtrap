# Linear

This guide connects Mothtrap to Linear. Then a member creates a Linear issue from a Mothtrap issue, or links a Linear issue that exists.

Mothtrap uses one Linear API key for each organization. There is no Linear OAuth app.

## The API key

A Linear API key acts as the person who made it. Linear shows that person as the author of each ticket. If that person leaves the Linear workspace, Linear refuses the key, and the tickets stop. Then an admin pastes a new key.

To make a key:

1. In Linear, open **Settings**, then **Security and access**.
2. Make a personal API key. Copy it.

Mothtrap stores the key encrypted with `APP_KEY`. No page, log line, prop or API answer shows the key. The Integrations page shows only the workspace name and the last 4 characters of the key.

## Connect Linear

Only an owner or an admin of the organization can connect Linear.

1. In Mothtrap, open **Integrations**.
2. Paste the key in **Linear API key**.
3. Click **Connect Linear**.
4. In **Team of new tickets**, pick the team.
5. Click **Save Linear settings**.

Mothtrap checks the key with the Linear `viewer` and `teams` queries. If Linear refuses the key, Mothtrap saves nothing and shows "Linear refused the key (401)."

To change the key, paste a new key in **New Linear API key (optional)**, then click **Save Linear settings**. If the field is empty, Mothtrap keeps the stored key. To remove the connection, click **Remove Linear**. The tickets stay in Linear, and their links stay on the issues.

## Create a Linear issue

1. On the issue page, open the menu **Ticket**. Then click **Create a Linear issue**.
2. Read the title and the body. If necessary, change them.
3. Click **Create ticket**.

Mothtrap creates the issue in the team of new tickets with the Linear `issueCreate` call. Then it adds a link back to the Mothtrap issue with `attachmentLinkURL`. The issue page shows the ticket as a link, for example `ENG-42`. The activity shows "created the Linear issue `ENG-42`".

- The body is the same as for a GitHub issue: the link to the issue, the short id, the error, the culprit, the counts and the app frames. It has no user data, no request headers, no local variables and no breadcrumbs.
- An error message can hold personal data. Read the body before you send it.
- Each member can create a ticket, at most 10 each minute.
- Mothtrap calls only `https://api.linear.app/graphql`. Each call stops after 10 seconds.

If the create fails, Mothtrap saves nothing and shows the reason:

| Text | Action |
|---|---|
| "Linear refused the key (401). Ask an admin to reconnect Linear on the Integrations page." | An admin pastes a new key. |
| "Linear limits the requests of this key (429). Try again later." | Wait, then try again. |
| "Linear did not answer in 10 seconds." | Try again. |
| "Linear has no team `X` for this key. Pick another team on the Integrations page." | An admin picks another team. |

## Link a ticket

To save the URL of a Linear issue that exists, open the menu **Ticket** and click **Link a ticket**. Paste the URL, for example `https://linear.app/acme/issue/ENG-42`. A slug after the key is optional. A link calls no Linear API, so it works with no key. If the organization has no integration, the menu of an admin also has a link to the **Integrations** page.

**Unlink** removes the link in Mothtrap only. The issue stays open in Linear.

The REST API and the MCP `get-issue` tool give the tickets in the `tickets` field.

## Reconnect Linear

If Linear refuses the key later, Mothtrap saves the error on the connection.

- Admins see **Reconnect Linear** in the **Create ticket** menu and on the Integrations page.
- Members do not see the Linear item until an admin saves a key that Linear accepts.

To reconnect Linear:

1. Make a new API key in Linear.
2. Open **Integrations**.
3. Paste the key in **New Linear API key (optional)**.
4. Click **Save Linear settings**.

## See also

- [Shortcut](shortcut.md): Shortcut stories.
- [Jira](jira.md): Jira issues.
- [GitHub](github.md): code links, suspect commits, GitHub tickets and resolve by commit.
- [SECURITY.md](../../SECURITY.md): how Mothtrap stores the key.
