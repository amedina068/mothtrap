# Jira

This guide connects Mothtrap to Jira Cloud. Then a member creates a Jira issue from a Mothtrap issue, or links a Jira issue that exists.

Mothtrap uses one Jira site and one Atlassian API token for each organization. It works with Jira Cloud only (`<site>.atlassian.net`). It does not work with Jira Data Center.

## The API token

An Atlassian API token acts as the person who made it. Jira shows that person as the reporter of each issue. The person must have the permission to create issues in the project.

To make a token:

1. Open `https://id.atlassian.com/manage-profile/security/api-tokens`.
2. Click **Create API token**. Do not use a token with scopes, because Jira refuses it at the address of the site.
3. Pick an expiry date. Atlassian permits one year at most.
4. Copy the token.

When the token expires, Mothtrap creates no Jira issues until an admin pastes a new token. Write the date in your calendar.

Mothtrap stores the email and the token encrypted with `APP_KEY`. No page, log line, prop or API answer shows them. The Integrations page shows only the site, the name of the person and the last 4 characters of the token.

Atlassian does not permit an app on its Marketplace to collect API tokens. Mothtrap is not such an app: you run it, and the token stays in your database.

## Connect Jira

Only an owner or an admin of the organization can connect Jira.

1. In Mothtrap, open **Integrations**.
2. Type the address of the site in **Jira site**, for example `acme.atlassian.net`.
3. Type the email of the Atlassian account in **Atlassian account email**.
4. Paste the token in **Atlassian API token**.
5. Click **Connect Jira**.
6. In **Project of new issues**, pick the project.
7. Click **Save Jira settings**.

If the account can create issues in only one project, Mothtrap picks it. The list has the first 1,000 projects by key.

Mothtrap uses the type "Bug" when the project has it, else the first type. To use another type, pick it in **Type of new issues** and save again.

To change the token, paste a new token of the same account in **New Atlassian API token (optional)**, then click **Save Jira settings**. To use another account or another site, click **Remove Jira** and connect again. The issues stay in Jira, and their links stay on the Mothtrap issues.

## Create a Jira issue

1. On the issue page, open the menu **Ticket**. Then click **Create a Jira issue**.
2. Read the title and the body. If necessary, change them.
3. Click **Create ticket**.

Mothtrap creates the issue, then adds a web link back to the Mothtrap issue. The issue page shows the ticket as a link, for example `SHOP-42`.

- The body has the link to the issue, the short id, the error, the culprit, the counts and the app frames. It has no user data, no request headers, no local variables and no breadcrumbs.
- Mothtrap converts paragraphs, bold text, code, links and code blocks to the format of Jira. Other Markdown stays as text.
- An error message can hold personal data. Read the body before you send it.
- Each member can create a ticket, at most 10 each minute.
- Mothtrap calls only the site of the connection. Each call stops after 10 seconds.

If the create fails, Mothtrap saves nothing and shows the reason:

| Text | Action |
|---|---|
| "Jira refused the token (401). Ask an admin to reconnect Jira on the Integrations page." | The token expired, or a person revoked it. An admin pastes a new token. |
| "Jira did not accept the issue: Team is required." | The project needs a field that Mothtrap does not send. An admin picks another type or project, or makes the field optional in Jira. |
| "Jira limits the requests of this token (429). Try again later." | Wait, then try again. |
| "Jira did not answer in 10 seconds." | Look for the issue in Jira first. If it is not there, try again. |

## Link a Jira issue

To save the URL of a Jira issue that exists, open the menu **Ticket** and click **Link a ticket**. Paste the URL, for example `https://acme.atlassian.net/browse/SHOP-42`. The URL of an open issue on a board is also good. A link calls no Jira API, so it works with no token.

**Unlink** removes the link in Mothtrap only. The issue stays in Jira.

If a person closes the Jira issue, the Mothtrap issue does not change. Resolve the issue in Mothtrap.

The REST API and the MCP `get-issue` tool give the tickets in the `tickets` field.

## Reconnect Jira

If Jira refuses the token later, Mothtrap saves the error on the connection.

- Admins see **Reconnect Jira** in the **Ticket** menu and on the Integrations page.
- Members do not see the Jira item until an admin saves a token that Jira accepts.

To reconnect Jira:

1. Make a new API token with the same Atlassian account.
2. Open **Integrations**.
3. Paste the token in **New Atlassian API token (optional)**.
4. Click **Save Jira settings**.

## See also

- [Linear](linear.md): Linear tickets.
- [Shortcut](shortcut.md): Shortcut stories.
- [GitHub](github.md): code links, suspect commits, GitHub tickets and resolve by commit.
- [SECURITY.md](../../SECURITY.md): how Mothtrap stores the token.
