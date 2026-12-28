# Single sign-on

This guide connects Mothtrap to the identity provider of your company with OpenID Connect (OIDC). After the setup, the login page has one main button: **Log in with single sign-on**.

One instance has one identity provider. Each member can use it, and it has no extra cost.

## Contents

- [Set up](#set-up)
- [Google Workspace](#google-workspace)
- [Microsoft Entra ID](#microsoft-entra-id)
- [Okta](#okta)
- [Keycloak](#keycloak)
- [Who can log in](#who-can-log-in)
- [Passwords](#passwords)
- [The confirmation before a sensitive page](#the-confirmation-before-a-sensitive-page)
- [If the identity provider is down](#if-the-identity-provider-is-down)
- [Turn off single sign-on](#turn-off-single-sign-on)
- [Limits](#limits)
- [Troubleshooting](#troubleshooting)

## Set up

1. If the instance is new, open the setup page and make the instance owner first. Single sign-on cannot make the first owner.
2. Run `docker exec mothtrap mothtrap doctor`. The check `sso` shows the callback URL.
3. Make a client at your identity provider. The sections below have the steps.
4. Set the variables of this table. Put them in the file of the installer option `--env-file`, or in `.env` of the Compose stack.
5. Run the installer again, or start the stack again.
6. Run `docker exec mothtrap mothtrap doctor` again. The check `sso` reads the provider and shows `ok`.
7. Open the login page in a private window and log in.

| Variable | Use |
|---|---|
| `OIDC_ISSUER` | The issuer URL of the provider, for example `https://accounts.google.com`. |
| `OIDC_CLIENT_ID` | The client ID that the provider gives. |
| `OIDC_CLIENT_SECRET` | The client secret that the provider gives. |
| `OIDC_ALLOWED_DOMAINS` | Optional. A comma-separated list of email domains, for example `example.com,example.org`. A person of these domains gets an account at the first login. |

The callback URL is `APP_URL` with `/auth/oidc/callback`, for example `https://errors.example.com/auth/oidc/callback`. The provider needs this exact URL.

Single sign-on is on when the first three variables have a value. If one of them is missing, the server starts and single sign-on stays off. The log and `doctor` then name the missing variable.

The issuer must start with `https://`. Mothtrap accepts `http://` only for this computer (`localhost`, `127.0.0.1` and `::1`). The provider can have a private address.

Mothtrap asks for the scopes `openid`, `profile` and `email`. It sends the client secret in the body of the token request (`client_secret_post`).

## Google Workspace

These steps follow the Google documentation of December 2026: [Manage OAuth clients](https://support.google.com/cloud/answer/15549257) and [Manage app audience](https://support.google.com/cloud/answer/15549945).

1. In the Google Cloud console, open a project that belongs to your Google Cloud organization.
2. Open **Google Auth Platform**, then **Audience**. Set **User type** to **Internal**. Google then refuses each account outside your organization.
3. Open **Clients** and click **Create client**.
4. Select the type **Web application**.
5. In **Authorized redirect URIs**, add the callback URL.
6. Click **Create**. Copy the client ID and the client secret now, because Google shows the secret one time.

```bash
OIDC_ISSUER=https://accounts.google.com
```

CAUTION: Do not use the user type **External** together with `OIDC_ALLOWED_DOMAINS`, unless you control each address of the domain. A person can keep a Google account with an address of your domain after the person leaves.

## Microsoft Entra ID

These steps follow the Microsoft documentation of December 2026: [Register an application](https://learn.microsoft.com/en-us/entra/identity-platform/quickstart-register-app), [Add a redirect URI](https://learn.microsoft.com/en-us/entra/identity-platform/how-to-add-redirect-uri) and [Add credentials](https://learn.microsoft.com/en-us/entra/identity-platform/how-to-add-credentials).

1. In the Microsoft Entra admin center, open **Entra ID**, then **App registrations**, then **New registration**.
2. For the account types, select **Single tenant only**. Then click **Register**.
3. Copy the **Application (client) ID** and the **Directory (tenant) ID**.
4. Open **Authentication**, click **Add Redirect URI**, and select **Web**. Add the callback URL and click **Configure**.
5. Open **Certificates & secrets**, then **Client secrets**, then **New client secret**. Copy the **Value**, not the ID. The secret works for 24 months at most, so note its end date.
6. Open **Token configuration**, then **Add optional claim**, then **ID**. Add `email` and `auth_time`.

```bash
OIDC_ISSUER=https://login.microsoftonline.com/<tenant id>/v2.0
```

Use the tenant ID, not a domain name. Mothtrap refuses `common`, `organizations` and `consumers`, because they accept the accounts of each tenant.

Microsoft does not say if an email is verified. Mothtrap accepts the email only when the tenant in the token is the tenant in `OIDC_ISSUER`. The administrators of your tenant control the emails of its users, so an administrator of the tenant can open the Mothtrap account of each member. A guest of the tenant counts as a user of the tenant. If the token has the optional claim `xms_edov` with the value false, Mothtrap does not accept the email.

By default, each user of the tenant can log in at Microsoft. To limit it, open **Enterprise apps**, then the app, then **Properties**. Set **Assignment required?** to **Yes**, and add the people in **Users and groups**.

## Okta

These steps follow the Okta documentation of December 2026: [Create OpenID Connect app integrations](https://help.okta.com/oie/en-us/content/topics/apps/apps_app_integration_wizard_oidc.htm) and [Client authentication methods](https://developer.okta.com/docs/api/openapi/okta-oauth/guides/client-auth).

1. In the Admin Console, open **Applications**, then click **Create App Integration**.
2. Select **OIDC - OpenID Connect** and **Web Application**.
3. In **Sign-in redirect URIs**, add the callback URL.
4. In **Assignments**, select the people or the groups that can log in. Then click **Save**.
5. Copy the client ID and the client secret from **General**, **Client Credentials**.
6. Set the client authentication of the app to `client_secret_post`. A new app uses `client_secret_basic`, and the Admin Console has no field for it. Use the property `credentials.oauthClient.token_endpoint_auth_method` of the Okta Apps API.

```bash
OIDC_ISSUER=https://<your Okta domain>
```

For a custom authorization server, the issuer has a path, for example `https://<your Okta domain>/oauth2/default`.

The Okta documentation does not say clearly if Okta accepts the secret in the body for an app with `client_secret_basic`. If the log of Mothtrap shows `invalid_client`, do step 6.

## Keycloak

These steps follow the [Keycloak Server Administration Guide](https://www.keycloak.org/docs/latest/server_admin/index.html).

1. In the admin console, select your realm. Open **Clients** and click **Create client**.
2. Keep the client type **OpenID Connect** and type a **Client ID**. Click **Next**.
3. Turn on **Client authentication**. Keep **Standard flow** on. Click **Next**.
4. In **Valid redirect URIs**, add the callback URL. Click **Save**.
5. Copy the client secret from the tab **Credentials**.
6. Make sure that **Email verified** is on for each user. A user can also verify the email when **Verify email** is on in the realm settings.

```bash
OIDC_ISSUER=https://<your Keycloak host>/realms/<realm>
```

## Who can log in

At the first login, Mothtrap uses the first rule that matches:

1. **The identity is known.** The person logs in. Mothtrap knows a person by the issuer and the subject (`sub`), so a new email at the provider changes nothing.
2. **A user with the same email exists.** Mothtrap links the identity to this user. The provider must have verified the email, and Mothtrap must have verified it too. The user must have no other identity of this provider.
3. **An invitation for this email is open.** Mothtrap makes the user with the role of the invitation.
4. **The domain of the email is in `OIDC_ALLOWED_DOMAINS`.** Mothtrap makes the user as a member, never as an admin or an owner. Mothtrap compares the full domain: `sub.example.com` is not `example.com`.
5. **No rule matches.** Mothtrap refuses the login and tells the person to ask an admin for an invitation.

A login with an email that the provider did not verify works only for a known identity.

If a user has two-factor authentication in Mothtrap, Mothtrap asks for the code after the provider.

## Passwords

When single sign-on is on, only an instance owner can use a password. Mothtrap refuses the password login, the password reset and the password change of each other user. The answer is the same for each email, so it does not show who has an account.

Open sessions, API tokens and MCP tokens continue to work when you turn on single sign-on.

A user that single sign-on made has a random password that nobody knows.

## The confirmation before a sensitive page

Some pages ask the user to confirm that it is the same person, for example the security page and the API tokens. With single sign-on, the provider does this confirmation: Mothtrap sends the user there and asks for a new login. The same confirmation is necessary to delete an account or to change its email, and it must then be less than 5 minutes old. An instance owner can also use the password.

Not each provider asks for the password again:

- **Google** does not document a forced login. A person with an open Google session can come back with no password.
- **Microsoft Entra ID, Okta and Keycloak** document that they ask for the login again.

When the provider sends the time of the login (`auth_time`), Mothtrap refuses an old login. When the provider does not send it, Mothtrap cannot know. For a second check that does not depend on the provider, turn on two-factor authentication in Mothtrap. It protects the login, not the confirmation.

## If the identity provider is down

Mothtrap starts and receives events when the provider is down. Only the login with single sign-on stops. The instance owner has two ways in:

- Open the login page, click **Use a password**, and log in with the password.
- If the owner has no password, make a link on the server. It sets a new password one time:

  ```bash
  docker exec mothtrap mothtrap user:password owner@example.com
  ```

## Turn off single sign-on

1. Remove the `OIDC_*` variables and restart Mothtrap.
2. Tell each user with no password to use **Forgot password** on the login page.
3. If the server sends no email, make a link for each user: `docker exec mothtrap mothtrap user:password person@example.com`.

Mothtrap keeps the identities. If you turn on the same provider again, each person logs in as before.

## Limits

- Mothtrap supports OpenID Connect only. It has no SAML and no SCIM.
- One instance has one identity provider.
- **A person who leaves your company keeps an open session.** The provider does not tell Mothtrap about it. Remove the person on the Members page, and revoke the API tokens of the person.
- A login at the provider does not change the role, the name or the email in Mothtrap.
- If a person gets a new account at the provider with a new subject, Mothtrap refuses the login. No command removes the old identity yet.
- If a user changed the email in Mothtrap and did not verify it, the first login cannot link. Turn off single sign-on, let the user log in and verify the email, then turn it on again.

What we tested: a full login against a real Keycloak 26 server, and automatic tests with a fake provider. No test ran with a real Google Workspace, Microsoft Entra ID or Okta account. The steps for these three come from their documentation.

## Troubleshooting

Run `docker exec mothtrap mothtrap doctor` first and read the check `sso`. Then read the log with `docker logs mothtrap`. The login page never shows the detail of a fault, and the log never has a token or the client secret.

| Problem | Cause and correction |
|---|---|
| The login page has no button. | A variable is missing, or the issuer is not valid. `doctor` says which one. |
| The provider says that the redirect URI does not match. | Copy the callback URL from `doctor` to the provider. If the address is wrong, correct `APP_URL`. |
| `doctor` says that the provider has another issuer. | Set `OIDC_ISSUER` to the exact value in the message. A `/` at the end counts. |
| The log shows `invalid_client`. | The client ID or the secret is wrong, the secret expired, or the client does not accept `client_secret_post`. |
| "Your email is not verified" | Verify the email at the provider. For Keycloak, turn on **Email verified** for the user. |
| "Mothtrap cannot link your account" | Mothtrap did not verify the email of the account, or the account has another identity. Read [Limits](#limits). |
| "You have no access" | Invite the person on the Members page, or add the domain to `OIDC_ALLOWED_DOMAINS`. |
| The log says that the ID token expired. | The clock of the server is wrong. Synchronize it with NTP. |
| "This login is too old" | The person was at the provider for more than 30 minutes, or opened Mothtrap at another address than `APP_URL`. |
