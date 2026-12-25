# GitHub

This guide connects Mothtrap to GitHub. After the setup, Mothtrap does these tasks:

- **Code links.** Each app frame of a stack trace opens its file and line on GitHub.
- **Suspect commits.** A new issue shows up to 3 commits that can be its cause.
- **Tickets.** A member creates a GitHub issue from a Mothtrap issue, or links a GitHub issue that exists.
- **Resolve by commit.** A commit or a merged pull request with `Fixes MOTH-123` resolves the issue.

Code links need only a repository link. The other tasks need the GitHub App.

## Contents

- [Set up](#set-up)
- [Code links](#code-links)
- [Suspect commits](#suspect-commits)
- [Tickets](#tickets)
- [Resolve by commit](#resolve-by-commit)
- [GitHub Enterprise Server](#github-enterprise-server)
- [Troubleshooting](#troubleshooting)

## Set up

The setup has 3 steps. The **Integrations** page shows each step with its state: **Done**, **Next step** or **Not started**.

| Step | Who does it |
|---|---|
| 1. Create the GitHub App | The instance owner, one time for each instance. |
| 2. Install the app on your repositories | An owner or an admin of each Mothtrap organization. |
| 3. Pick the repository of each project | An owner or an admin of the Mothtrap organization. |

Open Mothtrap at the address in `APP_URL`. GitHub sends the browser back to that address, and the login of another address does not work there.

### 1. Create the GitHub App

Each instance creates its own GitHub App, because there is no central Mothtrap server. Only the instance owner can create or remove the app. The app holds the credentials for the whole instance.

1. If you want the webhook, set `APP_URL` to a public `https` address. Read [The webhook needs a public URL](#the-webhook-needs-a-public-url).
2. As the instance owner, open **Integrations**.
3. In **Owner of the repositories**, select a GitHub organization or your personal account.
4. For an organization, type its name in **GitHub organization**. You must be an owner of the organization on GitHub.
5. Keep the **App name**, or type a new one. App names are unique on github.com. You can change the name on GitHub in step 10.
6. For GitHub Enterprise Server, type the host in **GitHub Enterprise Server host (optional)**. For github.com, leave it empty.
7. If other GitHub accounts must install the app, select **Allow other GitHub accounts to install the app**.
8. Click **Create the GitHub App**. The next page shows the app and its permissions. GitHub has no app yet.
9. Click **Continue to GitHub**. Finish the next step within 10 minutes.
10. On GitHub, read the app name. If GitHub says that the name is taken, type another name there.
11. Click **Create GitHub App**. GitHub sends you back to Mothtrap, and step 1 shows **Done**.

If you close GitHub before you click **Create GitHub App**, nothing changes. Start again from the Integrations page.

GitHub makes the app from a manifest. The manifest asks for these permissions:

| Permission | Access | Use |
|---|---|---|
| Metadata | Read | The list of repositories. |
| Contents | Read | The commits, the compare of two commits and the blame. |
| Issues | Write | The GitHub tickets. |
| Pull requests | Read | The merged pull requests of the webhook. |

The app gets the webhook events `push`, `pull_request` and `repository`. GitHub also sends `installation` and `installation_repositories` to each app.

### 2. Install the app

An owner or an admin of each Mothtrap organization installs the app on the repositories of that organization.

1. Open **Integrations**. Click **Connect GitHub**.
2. On GitHub, select the repositories. Click **Install**.
3. If GitHub asks you to authorize the app, authorize it. Mothtrap uses the authorization one time, to make sure that the installation is yours.
4. GitHub sends you back to Mothtrap. The Integrations page shows the installation.

If you are not an owner of the GitHub organization, GitHub sends a request to the owners. An approval on GitHub does not connect Mothtrap. Ask an owner of the GitHub organization to log in to Mothtrap as an admin of this organization and click **Connect GitHub**. If GitHub shows no **Install** button, read [GitHub shows no Install button](#github-shows-no-install-button).

Mothtrap asks GitHub for the installations of your GitHub user. The installation must be in that list. Thus a member of one organization cannot claim the installation of another organization. One installation links to one Mothtrap organization only.

### 3. Pick a repository

1. As an owner or an admin, open **Integrations**. Click **Pick the repository of** the project. For another project, open its **Settings**.
2. In **Repository**, pick the repository in **Repository on GitHub**.
3. Keep the **Default branch**, or change it.
4. If the app is in a folder of a monorepo, type the folder in **Source root (optional)**, for example `apps/shop`.
5. If the frames show a full server path, add the folder of the app in **Path prefixes (optional)**. The table below gives the usual prefix of each host.
6. Click **Save the repository link**.

The section then shows the frames of the latest event, each with its link. If a frame shows "No link", correct the prefixes.

| Host | Path in the frame | Prefix |
|---|---|---|
| Docker image | `/var/www/html/app/X.php` | `/var/www/html/` |
| Laravel Forge | `/home/forge/shop.example.com/app/X.php` | `/home/forge/shop.example.com/` |
| Envoyer or Deployer | `/home/forge/shop/releases/20261216100000/app/X.php` | `/home/forge/shop/releases/*/` |
| Laravel Vapor | `/var/task/app/X.php` | `/var/task/` |

- A `*` in a prefix matches one folder.
- A project can have at most 10 prefixes.
- The Mothtrap SDKs send a path relative to the project folder. Then the frames need no prefix.
- Mothtrap removes a leading `./`, `webpack:///`, `webpack://<name>/` and `vite://` from a path.

With no GitHub App, type `owner/name` in place of the picker. Then the code links work, and the other tasks do not.

## Code links

On the issue page, each app frame has a link to its file and line on GitHub. The link opens in a new tab.

The link uses the commit of the release. Mothtrap finds the commit in this order:

1. The commit of a deploy of the release (see [Send a deploy](../../README.md#send-a-deploy)).
2. A release name that is a commit SHA of 40 hex characters. The Mothtrap PHP SDKs use the commit of `.git/HEAD` as the default release.
3. A short SHA of 7 to 39 hex characters after the last `+` or `@` of the release name, for example `shop@2026.12.18+a1b2c3d`. The short SHA must have one letter from `a` to `f`. Thus a build number, for example `20261216`, is not a SHA.

With no commit, the link opens the default branch, and the frame shows "Branch". Then the line can be different from the line of the event.

The link needs no token. Your browser opens the repository with your GitHub login, so a private repository works for each person who can read it. Minified JavaScript frames get a link after you upload the source maps (see [Upload source maps](../../README.md#upload-source-maps)).

## Suspect commits

When a new issue arrives in a project with a picked repository, the issue page shows the card **Suspect commits** within about one minute. The card lists up to 3 commits. Each commit has its short SHA, the first line of its message, its author, its date and a reason:

- "Changed `app/Services/Payments.php` in release `shop@1.1+a1b2c3d`": the commit changed the file of an app frame between the previous release and the release of the event.
- "Last changed line 44 of `app/Services/Payments.php`": the GitHub blame of the newest app frame with a line.

Mothtrap reads the files of the first 5 app frames. The previous release is the last deploy before the deploy of the release, in the same environment, with another commit. With no deploys, it is the older release with another commit.

- Each member can click **Find suspect commits** to start a new lookup. A user can do this 5 times each minute.
- A project gets at most 100 lookups in one hour.
- `GET /api/v1/issues/{issue}` and the MCP `get-issue` tool give the same data in `suspect_commits`.

If the card has no commit, it shows the reason. The [troubleshooting](#suspect-commits-card) table lists each text.

## Tickets

### Create a GitHub issue

1. On the issue page, open the menu **Ticket**. Then click **Create a GitHub issue**.
2. Read the title and the body. If necessary, change them.
3. Click **Create ticket**.

Mothtrap creates the ticket in the picked repository of the project. The issue page then shows the ticket as a link, for example `acme/shop#57`.

- The body has the link to the issue, the short id, the error, the culprit, the counts and the app frames. It has no user data, no request headers, no local variables and no breadcrumbs.
- An error message can hold personal data. Read the body before you send it.
- The error text is in code spans, so a `@name` or a `#123` in it does not notify a person or link an issue on GitHub.
- Each member can create a ticket, at most 10 each minute.

### Link a ticket

To save the URL of a GitHub issue that exists, open the menu **Ticket** and click **Link a ticket**. A link calls no GitHub API, so it works with no GitHub App. If the organization has no integration, the menu of an admin also has a link to the **Integrations** page. **Unlink** removes the link in Mothtrap only. The ticket stays open on GitHub.

The REST API and the MCP `get-issue` tool give the tickets in the `tickets` field.

## Resolve by commit

### The fix reference

Put a fix reference in a commit message, or in the title or the body of a pull request:

```text
Refund the order one time

Fixes MOTH-123
```

- The keywords are `fix`, `fixes`, `fixed`, `close`, `closes`, `closed`, `resolve`, `resolves` and `resolved`, in any case. A `:` after the keyword is optional.
- Put one or more short ids after the keyword, with `,` or `and` between them: `Closes: MOTH-12, MOTH-13 and MOTH-14`.
- The URL of an issue page on your instance also works: `Fixes https://errors.example.com/projects/3/issues/123`. The host must be the host of `APP_URL`.
- A short id with no keyword changes nothing. `See MOTH-12` only names the issue.
- `MOTH-12abc` is not a reference.
- Mothtrap reads at most 20 references from one commit or one pull request.
- `MOTHTRAP_ISSUE_PREFIX` sets the prefix. The default is `MOTH`.

Mothtrap resolves the issue in two ways. Path A is fast. Path B is exact, because Mothtrap knows the release that holds the commit. Use both if you can.

### Path A: the webhook

GitHub sends `push` and `pull_request` to `APP_URL/api/integrations/github/webhook`. Mothtrap acts only on these deliveries:

- A push to the default branch of the repository link. Mothtrap reads the message of each commit of the push.
- A pull request that is merged into the default branch. Mothtrap reads the title and the body. The merge commit gives the SHA.

Each issue of the project that a commit names changes to "Resolved in the next release". The activity shows "resolved the issue in the next release after R with commit `a1b2c3d` in `acme/shop`". An event of the current release does not reopen the issue. An event of a later release reopens it.

Path A has these limits:

- GitHub must reach the instance. Read [The webhook needs a public URL](#the-webhook-needs-a-public-url).
- A push to another branch changes nothing.
- A pull request that is closed with no merge changes nothing.
- If the issue has no release, Mothtrap does not resolve it, because each old event then reopens it. The activity shows "referenced the issue in commit `a1b2c3d`" only.
- A delivery larger than 2 MiB gets `413`. Path B still finds the commits of a big push.

### Path B: the deploy scan

Path B needs only outbound calls to GitHub, so it works behind a firewall. It needs these items:

1. Deploys with a commit: `commit.sha` in the `deploy` item (see [Send a deploy](../../README.md#send-a-deploy)).
2. A previous deploy with a commit in the same environment. The first deploy of an environment resolves nothing.

Each minute, the schedule finds the new deploys with a commit. A job reads the commits between the previous deploy and the new deploy with the GitHub compare call. Each issue of the project that a commit names changes to "Resolved in release R", where R is the release of the deploy. An event of R or of a later release reopens the issue. An event of an older release does not.

Path B has these limits:

- The job reads at most 1,000 commits. A larger compare gets the state `too_large` and changes nothing.
- A rollback changes nothing. If the commit of the new deploy is not after the commit of the previous deploy, the state is `rollback`.
- If the deploy names another repository than the repository link, the state is `repository_mismatch`.
- The schedule skips a deploy that the server got more than 24 hours before. Thus the first scan after the upgrade to v0.6.0 resolves nothing with old commits.

### From "next release" to release R

An issue that path A resolved "in the next release" moves to "Resolved in release R" when the deploy scan finds the same commit. The activity then has a second row: "resolved the issue in R with commit `a1b2c3d` in `acme/shop`".

The card **Fixed by commits** on the issue page lists each commit that named the issue. Each row shows where Mothtrap found the commit: "Push", "Pull request #57" or "Deploy scan".

### User choices win

Mothtrap changes no issue in these cases:

- A user resolved the issue with no release, or in a fixed release.
- A user muted the issue.
- A user resolved the issue in the next release, and the webhook sends a commit. The deploy scan still sets the exact release.
- The issue belongs to another project. A commit resolves only the issues of the projects that link to its repository. Mothtrap compares the GitHub id of the repository, so a rename does not break the check.
- The commit named the issue before. A second deploy of the same commit, for example to production after staging, writes no second activity row. The push and the merged pull request of the same commit also write one row.

The resolve sends no alert, as a resolve by a user sends none.

### The state of the two paths

The **Repository** section of the project settings shows these values:

- **Last webhook**: the time of the last delivery of the GitHub App. "Never" means that GitHub sent no delivery yet. Then the section says that resolve by commit uses deploys only.
- **Last deploy with a commit**: the time and the environment of the newest deploy with a commit, and the text of its scan state.

## GitHub Enterprise Server

Mothtrap supports GitHub Enterprise Server in the data model and in the setup form. It is tested with fakes only, not with a real GitHub Enterprise Server.

- Type the host in **GitHub Enterprise Server host (optional)**, for example `github.example.com`. Mothtrap uses `https://<host>` for the pages and `https://<host>/api/v3` for the API.
- The host can be on a private network. Mothtrap allows a private address for that host only.
- Loopback, link-local, multicast and cloud metadata addresses stay blocked. Mothtrap resolves the host one time and connects only to the checked addresses. It follows no redirect.
- The host must use `https`.
- The instance can have one GitHub App for each host: one for github.com and one for each GitHub Enterprise Server.
- A repository link can use only github.com or the host of a GitHub App. A member cannot make links to a host that the owner did not set up.

If you test Mothtrap with a real GitHub Enterprise Server, open an issue with the version and the result.

## Troubleshooting

### Continue to GitHub does nothing

In v0.6.0 to v0.9.1, the button **Continue to GitHub** does nothing and shows no message. The browser blocks the form, because the page keeps the content security policy of the page before it. The browser console shows `violates the following Content Security Policy directive: "form-action`.

To correct the fault, upgrade to v0.9.2 or later. To create the app in v0.6.0 to v0.9.1, do these steps:

1. On **Integrations**, fill in the form. Click **Create the GitHub App**.
2. On the next page, the page with the button **Continue to GitHub**, reload the page (F5).
3. Click **Continue to GitHub** within 10 minutes of step 1.

In a later version, the page can say "The browser did not open GitHub." Click **Reload the page**, then **Continue to GitHub**.

### The setup stops on GitHub

| Problem | Action |
|---|---|
| GitHub shows a `404` page after **Continue to GitHub**. | Your GitHub account is not an owner of the organization, or the name of the organization is not correct. Log in to GitHub as an owner, or type the correct name. |
| GitHub says that the app name is taken. | Type another name on the page of GitHub. |
| "This page expired." or "The setup of the GitHub App expired." | The setup is valid for 10 minutes. Start again. |
| "The setup of the GitHub App expired or is not valid." or "Mothtrap did not get the keys of the new GitHub App." | GitHub possibly created the app, but Mothtrap has no keys for it. On GitHub, open **Settings**, **Developer settings**, **GitHub Apps**. Delete the app, then start again. |
| "You opened Mothtrap on another address than APP_URL." | Open Mothtrap at the address in `APP_URL`, or correct `APP_URL` and restart Mothtrap. |
| "An owner of the GitHub organization must approve the app." | An approval on GitHub does not connect Mothtrap. Ask an owner of the GitHub organization to log in to Mothtrap as an admin of this organization and click **Connect GitHub**. If GitHub shows no **Install** button, read [GitHub shows no Install button](#github-shows-no-install-button). |
| "You did not authorize the app on GitHub." | Click **Connect GitHub**, then authorize the app. If GitHub shows no **Install** button, read [GitHub shows no Install button](#github-shows-no-install-button). |
| "GitHub did not list this installation for your GitHub account." | Log in to GitHub with the account that installed the app. Then click **Connect GitHub** again. If GitHub shows no **Install** button, read [GitHub shows no Install button](#github-shows-no-install-button). |
| "This GitHub installation belongs to another organization." | Remove the installation from the other Mothtrap organization, or install the app on another GitHub account. |
| Step 2 says "GitHub suspended the installation." | Click **Change the repositories on GitHub** in the list. On GitHub, unsuspend the installation. |
| Step 2 says "The app was removed from GitHub." | Click **Connect GitHub** to install the app again. Then pick the repository of each project again, because the old links point to the removed installation. |
| You deleted the GitHub App on GitHub, but step 1 still shows **Done**. | GitHub does not tell Mothtrap that the app is gone. On the Integrations page, click **Remove the GitHub App**. Then create the app again. |
| `doctor` says "No organization installed the app yet." | Do step 2 of the setup. |

### GitHub shows no Install button

GitHub installs the app before it asks for the authorization. If you cancel the authorization, or if the step expires, the app is installed on GitHub but Mothtrap does not know the installation. **Connect GitHub** then opens a page with no **Install** button.

CAUTION: Make sure that no other Mothtrap organization uses the installation. The uninstall disconnects that organization too.

1. On GitHub, open the list of the installed apps. For an organization, open its **Settings**, then **GitHub Apps**. For a personal account, open **Settings**, **Applications**, **Installed GitHub Apps**.
2. Next to the app, click **Configure**. Then click **Uninstall**.
3. In Mothtrap, click **Connect GitHub**. Install the app and authorize it.

### The webhook needs a public URL

GitHub sends the webhook to `APP_URL/api/integrations/github/webhook`. GitHub must reach this URL from the internet.

- If `APP_URL` is `localhost` or a private address, the manifest turns the webhook off. A host that ends with `.local`, `.test`, `.internal`, `.lan` or `.home.arpa` gets the same result. The Integrations page then says "GitHub cannot reach this instance."
- If you change `APP_URL` to a public address after you created the app, open the settings of the app on GitHub. Set the callback URL to `APP_URL/integrations/github/setup`. In **Webhook**, set the URL to `APP_URL/api/integrations/github/webhook` and select **Active**. With the old callback URL, **Connect GitHub** does not come back to Mothtrap.
- A firewall must allow `POST` requests from the GitHub addresses to the webhook path. GitHub lists its addresses at `https://api.github.com/meta`, in `hooks`.
- The webhook route accepts at most 600 requests each minute from one address.

With no webhook, path B still resolves issues.

### Webhook delivery results

On GitHub, open the settings of the app, then **Advanced**, then **Recent Deliveries**. The answer of each delivery has a `message`:

| Status | `message` | Meaning | Action |
|---|---|---|---|
| `200` | `handled` | The delivery was a `ping`, or it changed an installation or a repository link. | None. |
| `202` | `queued` | The delivery has fix references for a linked repository. A job resolves the issues. | None. |
| `202` | `ignored` | Mothtrap does not use this delivery: a push to another branch, a pull request that is not merged, a commit with no fix reference, no project that links to the repository, or another event. | If you expected a resolve, make sure that the branch is the default branch of the repository link. Make sure that the message has a keyword. |
| `202` | `unclaimed` | No Mothtrap organization claimed the installation of the delivery. | Click **Connect GitHub** on the Integrations page, and install the app from there. If GitHub shows no **Install** button, read [GitHub shows no Install button](#github-shows-no-install-button). |
| `200` | `duplicate` | Mothtrap got this delivery id before. A redelivery does nothing. | None. |
| `401` | `The signature is missing.` or `The signature is not valid.` | The webhook secret of the delivery is not the secret that Mothtrap stores. | If you changed the secret on GitHub, remove the app in Mothtrap and create it again. |
| `413` | `The body is larger than 2 MiB.` | The push is too large. | None. Path B finds the commits at the next deploy. |
| `429` | `Too Many Attempts.` | One address sent more than 600 requests in one minute. | Wait for the time in `Retry-After`. |

### Deploy scan states

The **Repository** section of the project settings shows the text of the state of the newest deploy with a commit.

| State | Text | Action |
|---|---|---|
| `queued` | None. | Wait. The scan starts within one minute. |
| `done` | None. | None. The scan read the commits and resolved the named issues. |
| `no_repository` | "The project has no GitHub repository that the GitHub App can read." | Pick the repository in **Repository on GitHub**. Make sure that the installation is active. |
| `repository_mismatch` | "The deploy names another repository than `acme/shop`. Mothtrap changed no issue." | Send the repository of the link in `commit.repository`, or correct the repository link. |
| `no_previous` | "This is the first deploy with a commit in this environment. The next deploy resolves issues." | None. |
| `rollback` | "The commit of this deploy is not after the commit of the previous deploy. Mothtrap changed no issue." | None. GitHub gave the compare status `behind` or `diverged`: a rollback or a branch change. |
| `no_access` | "The GitHub App cannot read `acme/shop`. Add the repository to the installation on GitHub." | On GitHub, add the repository to the installation of the app. |
| `no_commit` | "GitHub cannot compare the commits `a1b2c3d` and `b4c5d6e`. Mothtrap changed no issue." With no text, the SHA of the deploy is not valid. | Push the commit to GitHub before the deploy. Send the full SHA of 40 characters. |
| `too_large` | "The compare of the two deploys is too large to read. Mothtrap changed no issue." | None. The compare has more than 1,000 commits. The next deploy scans again. |
| `failed` | The GitHub error, for example "GitHub did not answer in time.", or "The deploy scan failed." | The job tried 3 times. Read the log of the queue worker. Run `doctor` and read the `github` check. |
| `skipped` | "Mothtrap got this deploy more than 24 hours ago. Mothtrap did not scan it." | None. This happens to the old deploys after the upgrade. |

A GitHub rate limit does not change the state. The job waits until the reset of the limit, then reads the commits.

### Suspect commits card

| Text of the card | Action |
|---|---|
| "Connect GitHub on the Integrations page to see suspect commits." | Install the app and pick the repository. Only admins see this text. |
| "Mothtrap cannot find the commit of release `X`. Send deploys with a commit, or use the commit SHA as the release name." | Send deploys with `commit.sha`, or put the SHA in the release name. |
| "The event has no release. Send deploys with a commit, or use the commit SHA as the release name." | Set the release in the SDK. |
| "No app frame of this issue maps to a file in the repository. Check the path prefixes in the project settings." | Correct the path prefixes or the source root. |
| "The GitHub App cannot read `acme/shop`. Add the repository to the installation on GitHub." | On GitHub, add the repository to the installation. |
| "Mothtrap found no commit that changed the files of the stack trace." | None. |
| "Mothtrap skipped this lookup, because the project had 100 lookups in the last hour. Try again later." | Click **Find suspect commits** later. |
| "Mothtrap looks for suspect commits." | Wait. A GitHub rate limit makes the job wait until the reset. |
| "Mothtrap did not look for the suspect commits of this issue." | The issue is older than the repository link. Click **Find suspect commits**. |

### Other problems

| Problem | Action |
|---|---|
| The Integrations page says "APP_KEY changed or the private key is not valid." | Mothtrap cannot read the credentials. Remove the app and create it again. To keep the credentials after a key rotation, put the old key in `APP_PREVIOUS_KEYS`. |
| `doctor` reports `github` as `key_unreadable`. | The same problem. Remove the app and create it again. |
| `doctor` reports `github` as `clock_skew`. | The clock of the server is more than 30 seconds away from the clock of GitHub, so GitHub refuses the token of the app. Synchronize the clock with NTP. |
| A GitHub ticket fails with "GitHub refused the request (403). Ask the instance owner to accept the Issues permission." | On GitHub, open the installation of the app and accept the new permissions. |
| A GitHub ticket fails with "GitHub refused the request (404). The GitHub App cannot write issues in `acme/shop`." | Add the repository to the installation on GitHub. |
| The **Create ticket** menu says "The GitHub App cannot write issues in `acme/shop`." | Add the repository to the installation, then pick it again in the project settings. |
| A code link opens the wrong file. | Read the preview in the **Repository** section. Correct the path prefixes or the source root. |
