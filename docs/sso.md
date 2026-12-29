# Single sign-on

This guide connects Mothtrap to the identity provider of your company with OpenID Connect (OIDC). After the setup, the login page has one main button: **Log in with single sign-on**.

One instance has one identity provider. Each member can use it, and it has no extra cost.

## Contents

- [Before you turn it on](#before-you-turn-it-on)
- [Set up](#set-up)
- [Change the variables](#change-the-variables)
- [Google Workspace](#google-workspace)
- [Microsoft Entra ID](#microsoft-entra-id)
- [Okta](#okta)
- [Keycloak](#keycloak)
- [Who can log in](#who-can-log-in)
- [Passwords](#passwords)
- [The confirmation before a sensitive page](#the-confirmation-before-a-sensitive-page)
- [Repair the login of one person](#repair-the-login-of-one-person)
- [If the identity provider is down](#if-the-identity-provider-is-down)
- [Turn off single sign-on](#turn-off-single-sign-on)
- [Limits](#limits)
- [Troubleshooting](#troubleshooting)

## Before you turn it on

A member with an account keeps it: the first login with single sign-on links the person to the account with the same email. So do these checks first, while each member can still use a password.

1. Show the users: `docker exec mothtrap mothtrap user:list`.
2. **Review the members.** Remove each person who must not have access. Make sure that each account belongs to the person of its email.
3. **Review the API tokens.** Run `docker exec mothtrap mothtrap token:list` and revoke each token that you do not know. The first login ends no session and revokes no token of the account. If another person made the account first, the sessions and the tokens of that person continue to work.
4. Compare each email with the email of the person at the provider. Write down each difference, and correct it in step 7 of [Set up](#set-up). Do not change the emails now: Mothtrap must verify a new email first, and until then the member cannot open the dashboard.
5. Look at the column **Verified**. If it shows `no`, the first login of the person does not work. First make sure that the account belongs to the person with this email: a member can save the email of another person. Look at the name and the date in `user:list`. Then the person opens the link of the verification email, or you run `user:sso` after the setup.
6. Make sure that the password of the instance owner works. It is the way in when the provider is down.

## Set up

1. If the instance is new, open the setup page and make the instance owner first. Single sign-on cannot make the first owner.
2. Run `docker exec mothtrap mothtrap doctor`. The check `sso` shows the callback URL.
3. Make a client at your identity provider. The sections below have the steps.
4. Set the variables of this table. Put them in the file of the installer option `--env-file`, or in `.env` of the Compose stack. If you wrote down a different email, do not set `OIDC_ALLOWED_DOMAINS` yet. With a different email, it makes a second, empty account at the first login of the person.
5. Make the container again. [Change the variables](#change-the-variables) has the commands. A restart does not read the new values.
6. Run `docker exec mothtrap mothtrap doctor` again. The check `sso` reads the provider. It does not test the client ID or the client secret.
7. For each email that you wrote down, run `docker exec mothtrap mothtrap user:sso old@example.com --email=new@example.com`. The new email is the email at the provider.
8. Open the login page in a private window and log in. This tests the client ID and the secret.
9. If you want `OIDC_ALLOWED_DOMAINS` and did not set it, set it now. Then make the container again.

| Variable | Use |
|---|---|
| `OIDC_ISSUER` | The issuer URL of the provider, for example `https://accounts.google.com`. |
| `OIDC_CLIENT_ID` | The client ID that the provider gives. |
| `OIDC_CLIENT_SECRET` | The client secret that the provider gives. |
| `OIDC_ALLOWED_DOMAINS` | Optional. A comma-separated list of email domains, for example `example.com,example.org`. A person of these domains gets an account at the first login. |

The callback URL is `APP_URL` with `/auth/oidc/callback`, for example `https://errors.example.com/auth/oidc/callback`. The provider needs this exact URL.

Single sign-on is on when the first three variables have a value. If one of them is missing, the server starts and single sign-on stays off. The log and `doctor` then name the missing variable.

The issuer must start with `https://`. Mothtrap accepts `http://` only for this computer (`localhost`, `127.0.0.1` and `::1`). The provider can have a private address.

Mothtrap asks for the scopes `openid`, `profile` and `email`. It sends the client ID and the secret in the `Authorization` header (`client_secret_basic`) when the provider lists this method or has no list. Else it sends them in the form (`client_secret_post`). It never sends both.

## Change the variables

A container keeps the variables of its start. `docker restart` does not read the file again, so make the container again. The data stays in the volume.

If you used the installer, run it again with `--env-file` and the same options as the first time. For example:

```bash
curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh \
  | bash -s -- --domain=errors.example.com --env-file=/root/mothtrap.env
```

The installer also gets the newest image, unless `MOTHTRAP_VERSION` names a version.

If you use Docker Compose with the published image, change `.env` in the folder of the stack and run:

```bash
docker compose -f docker-compose.image.yml up -d
```

If you built the image from the source code, the command is `docker compose up -d`.

## Google Workspace

These steps follow the Google documentation of December 2026: [Configure the OAuth consent screen](https://developers.google.com/workspace/guides/configure-oauth-consent), [Manage OAuth clients](https://support.google.com/cloud/answer/15549257) and [Manage app audience](https://support.google.com/cloud/answer/15549945).

1. In the Google Cloud console, open a project that belongs to your Google Cloud organization.
2. Open **Google Auth Platform**. If it shows "Google Auth platform not configured yet", click **Get started**. Type an app name, select a support email, select the audience **Internal**, type a contact email, and accept the policy. Then click **Create**.
3. Open **Audience**. Make sure that **User type** is **Internal**. Google then refuses each account outside your organization.
4. Open **Clients** and click **Create client**.
5. Select the type **Web application**.
6. In **Authorized redirect URIs**, add the callback URL.
7. Click **Create**. Copy the client ID and the client secret now, because Google shows the secret one time.

```bash
OIDC_ISSUER=https://accounts.google.com
```

NOTE: Google does not say when a person logged in. So a person at an open browser of another person can confirm with no password. Read [The confirmation before a sensitive page](#the-confirmation-before-a-sensitive-page).

CAUTION: Do not use the user type **External** together with `OIDC_ALLOWED_DOMAINS`, unless you control each address of the domain. A person can keep a Google account with an address of your domain after the person leaves.

## Microsoft Entra ID

These steps follow the Microsoft documentation of December 2026: [Register an application](https://learn.microsoft.com/en-us/entra/identity-platform/quickstart-register-app), [Add a redirect URI](https://learn.microsoft.com/en-us/entra/identity-platform/how-to-add-redirect-uri), [Add credentials](https://learn.microsoft.com/en-us/entra/identity-platform/how-to-add-credentials) and [Optional claims](https://learn.microsoft.com/en-us/entra/identity-platform/optional-claims-reference).

1. In the Microsoft Entra admin center, open **Entra ID**, then **App registrations**, then **New registration**.
2. For the account types, select **Single tenant only**. Then click **Register**.
3. Copy the **Application (client) ID** and the **Directory (tenant) ID**.
4. Open **Authentication**, click **Add Redirect URI**, and select **Web**. Add the callback URL and click **Configure**.
5. Open **Certificates & secrets**, then **Client secrets**, then **New client secret**. Copy the **Value**, not the ID. The secret works for 24 months at most, so note its end date.
6. Open **Token configuration**, then **Add optional claim**, then **ID**. Add these claims:
   - `email`. Without it, no person can log in for the first time.
   - `auth_time`. Without it, only an instance owner can confirm before a sensitive page, with the password.
   - `xms_edov`. It says if the tenant owns the domain of the email. If the list does not show it, add it in **Manifest**, in `optionalClaims.idToken`.
7. Open **Users** and make sure that each person has an **Email** in the contact information. Microsoft sends no `email` claim for a user with an empty field.

```bash
OIDC_ISSUER=https://login.microsoftonline.com/<tenant id>/v2.0
```

Use the tenant ID, not a domain name. Mothtrap refuses `common`, `organizations` and `consumers`, because they accept the accounts of each tenant.

Microsoft does not say if an email is verified. Mothtrap accepts the email only when the tenant in the token is the tenant in `OIDC_ISSUER`. The administrators of your tenant control the emails of its users, so an administrator of the tenant can open the Mothtrap account of each user. The instance owner counts too, when the tenant has a user with the email of the owner. A guest of the tenant counts as a user of the tenant. If the claim `xms_edov` is false, Mothtrap does not accept the email.

By default, each user of the tenant can log in at Microsoft. To limit it, open **Enterprise apps**, then the app, then **Properties**. Set **Assignment required?** to **Yes**, and add the people in **Users and groups**.

CAUTION: With **Assignment required?** on, a user cannot give consent to the app, so each member gets "Need admin approval". An administrator must give the consent for the tenant:

1. Open **App registrations**, then the app, then **API permissions**.
2. Click **Add a permission**, then **Microsoft Graph**, then **Delegated permissions**.
3. Select `openid`, `profile` and `email`. Then click **Add permissions**.
4. Click **Grant admin consent**.
5. Test the login with a user who is not an administrator. A Global Administrator can log in with no assignment, so that test shows nothing.

Microsoft describes the setting in [Restrict an app to a set of users](https://learn.microsoft.com/en-us/entra/identity-platform/howto-restrict-your-app-to-a-set-of-users) and the consent in [Grant tenant-wide admin consent](https://learn.microsoft.com/en-us/entra/identity/enterprise-apps/grant-admin-consent).

## Okta

These steps follow the Okta documentation of December 2026: [Create OpenID Connect app integrations](https://help.okta.com/oie/en-us/content/topics/apps/apps_app_integration_wizard_oidc.htm) and [Client authentication methods](https://developer.okta.com/docs/api/openapi/okta-oauth/guides/client-auth).

1. In the Admin Console, open **Applications**, then click **Create App Integration**.
2. Select **OIDC - OpenID Connect** and **Web Application**.
3. In **Sign-in redirect URIs**, add the callback URL.
4. In **Assignments**, select the people or the groups that can log in. Then click **Save**.
5. Copy the client ID and the client secret from **General**, **Client Credentials**.

```bash
OIDC_ISSUER=https://<your Okta domain>
```

For a custom authorization server, the issuer has a path, for example `https://<your Okta domain>/oauth2/default`.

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
2. **A user with the same email exists.** Mothtrap links the identity to this user. The provider must have verified the email, and Mothtrap must have verified it too. The user must have no other identity of this provider. The sessions and the API tokens of the account stay.
3. **An invitation for this email is open.** Mothtrap makes the user with the role of the invitation.
4. **The domain of the email is in `OIDC_ALLOWED_DOMAINS`.** Mothtrap makes the user as a member, never as an admin or an owner. Mothtrap compares the full domain: `sub.example.com` is not `example.com`. If the person came from the page of an invitation for another email, Mothtrap refuses the login and says so.
5. **No rule matches.** Mothtrap refuses the login and tells the person to ask an admin for an invitation.

A login with an email that the provider did not verify works only for a known identity.

If a login gets a refusal, the button **Log in with another account** asks the provider for another account. It keeps the invitation. Keycloak shows the name of the last person again. To use another account there, click the button **Restart login** next to the name.

A member whom you remove from the organization keeps an account with no access. The person cannot delete it. If the person could, the next login makes a new member by rule 4.

If a user has two-factor authentication in Mothtrap, Mothtrap asks for the code after the provider.

## Passwords

When single sign-on is on, only an instance owner can use a password. Mothtrap refuses the password login, the password reset and the password change of each other user. The answer is the same for each email, so it does not show who has an account.

Open sessions, API tokens and MCP tokens continue to work when you turn on single sign-on.

A user that single sign-on made has a random password that nobody knows.

## The confirmation before a sensitive page

Some pages ask the user to confirm that it is the same person, for example the security page and the API tokens. With single sign-on, the provider does this confirmation: Mothtrap sends the user there and asks for a new login. The same confirmation is necessary to delete an account or to change its email, and it must then be less than 5 minutes old. An instance owner can also use the password.

The confirmation does not run the action that waited for it. The next page says that nothing changed yet, and the person does the action again.

Mothtrap reads the time of the login at the provider from the claim `auth_time` of the ID token. If the login is old, or if the claim is missing, Mothtrap refuses the confirmation:

- **Keycloak** sends the claim with its default client scope `basic`.
- **Okta** documents the claim for each ID token.
- **Microsoft Entra ID** sends it only as an optional claim. Step 6 of [Microsoft Entra ID](#microsoft-entra-id) is necessary.
- **Google** is the one exception. It does not send the claim, and it does not document a forced login. Mothtrap accepts the confirmation without the claim. So a person at an open browser can confirm with no password. If this is a risk for you, lock the screen of each computer, or use another provider.

Two-factor authentication in Mothtrap protects the login, not the confirmation.

## Repair the login of one person

With single sign-on, only an instance owner can change the own email in Mothtrap. The email decides who gets the account at the first login, so a member must not choose it. The operator repairs an account with one command.

First make sure that the account belongs to the person with this email. Look at the name and the date in `user:list`. A member can save the email of another person before single sign-on is on. If the account belongs to another person, do not run the command for it. Read [An account with the email of another person](#an-account-with-the-email-of-another-person).

If the account is correct, run the command:

```bash
docker exec mothtrap mothtrap user:sso person@example.com
```

The command removes the identity of the current provider from the account and sets the email as verified. The next login of the person links to the account again. The output shows the name, the organizations and the date of the account. Use the command in these cases:

- The person got a new account at the provider, with a new subject.
- Mothtrap did not verify the email of the account.

If the email at the provider is another one, add it. The command then also changes the email in Mothtrap:

```bash
docker exec mothtrap mothtrap user:sso old@example.com --email=new@example.com
```

CAUTION: The person with this email at the provider gets the account.

What occurs with the access of the account:

- If Mothtrap did not verify the email before, the sessions, the API tokens, the MCP tokens and the device logins end. An account that is not an instance owner also gets a new password that nobody knows, and two-factor authentication goes off. The person can turn it on again in the settings.
- An instance owner always keeps the password and two-factor authentication. A person who knows the password can still log in. To change the password and to turn off two-factor authentication, run `docker exec mothtrap mothtrap user:password <email> --reset-two-factor`. Then open the link that it prints, and set a new password. Two-factor authentication goes off at once, but the old password works until then.
- If Mothtrap verified the email before, the sessions, the tokens, the password and two-factor authentication stay.

### An account with the email of another person

Give the account an address that nobody uses. The email is then free, and its owner can log in as a new person:

```bash
docker exec mothtrap mothtrap user:sso person@example.com --email=unused@example.com
```

Then remove the account on the Members page. If no allowed domain has the email of the correct person, invite that person.

### A person with two accounts

If the email in Mothtrap was another one, the first login can make a second, empty account. The person then has only the role of a member, and no assigned issues. `user:sso old@example.com --email=new@example.com` gives the error `email_in_use`, because the second account has the new email.

1. Give the second account an address that nobody uses:

   ```bash
   docker exec mothtrap mothtrap user:sso new@example.com --email=unused@example.com
   ```

2. Give the old account the email at the provider:

   ```bash
   docker exec mothtrap mothtrap user:sso old@example.com --email=new@example.com
   ```

3. On the Members page, remove the second account. Its email is now `unused@example.com`.
4. Tell the person to log out of Mothtrap and to log in again. The login opens the old account with its role and its issues.

CAUTION: Make sure that the second account is empty. After step 3, the person cannot open it.

### A lost device

If a person lost the device for two-factor authentication, turn it off:

```bash
docker exec mothtrap mothtrap user:password person@example.com --reset-two-factor
```

For a person who is not an instance owner, this command makes no password link.

## If the identity provider is down

Mothtrap starts and receives events when the provider is down. Only the login with single sign-on stops. The instance owner has two ways in:

- Open the login page, click **Use a password**, and log in with the password.
- If the owner has no password, make a link on the server. It sets a new password one time:

  ```bash
  docker exec mothtrap mothtrap user:password owner@example.com
  ```

## Turn off single sign-on

1. Remove the `OIDC_*` variables. Then make the container again with the commands of [Change the variables](#change-the-variables).
2. Tell each user with no password to use **Forgot password** on the login page.
3. If the server sends no email, make a link for each user: `docker exec mothtrap mothtrap user:password person@example.com`.

Mothtrap keeps the identities. If you turn on the same provider again, each person logs in as before.

## Limits

- Mothtrap supports OpenID Connect only. It has no SAML and no SCIM.
- One instance has one identity provider.
- **A person who leaves your company keeps an open session.** The provider does not tell Mothtrap about it. Remove the person on the Members page, and revoke the API tokens of the person.
- A login at the provider does not change the role, the name or the email in Mothtrap.
- If a person gets a new account at the provider with a new subject, Mothtrap refuses the login. [Repair the login](#repair-the-login-of-one-person) with `user:sso`.

What we tested: a full login against a real Keycloak 26 server, and automatic tests with a fake provider. No test ran with a real Google Workspace, Microsoft Entra ID or Okta account. The steps for these three come from their documentation.

## Troubleshooting

Run `docker exec mothtrap mothtrap doctor` first and read the check `sso`. Then read the log with `docker logs mothtrap`. The login page never shows the detail of a fault, and the log never has a token or the client secret.

| Problem | Cause and correction |
|---|---|
| The login page has no button. | A variable is missing, or the issuer is not valid. `doctor` says which one. |
| The provider says that the redirect URI does not match. | Copy the callback URL from `doctor` to the provider. If the address is wrong, correct `APP_URL`. |
| `doctor` is `ok`, but the login does not work. | `doctor` does not test the client ID or the secret. Read the log. |
| `doctor` says that the provider has no discovery document. | The path of `OIDC_ISSUER` is wrong. Compare it with the example for your provider in this guide. |
| A new value of a variable does nothing. | `docker restart` keeps the old values. Read [Change the variables](#change-the-variables). |
| `doctor` says that the provider has another issuer. | Set `OIDC_ISSUER` to the exact value in the message. A `/` at the end counts. |
| The log shows `invalid_client`. | The client ID or the secret is wrong, or the secret expired. If the client at the provider has a fixed client authentication, set it to `client_secret_basic`. |
| "Your email is not verified" | Verify the email at the provider. For Keycloak, turn on **Email verified** for the user. For Microsoft Entra ID, the field **Email** of the user is empty, or the ID token has no claim `email`. Read steps 6 and 7 of [Microsoft Entra ID](#microsoft-entra-id). |
| "Mothtrap cannot link your account" | The message has the cause. First make sure that the account belongs to the person with this email: look at the name and the date in `user:list`. Then run `docker exec mothtrap mothtrap user:sso <email>`. Read [Repair the login of one person](#repair-the-login-of-one-person). If two accounts have the email, change one of them with `--email`. |
| "You used another account at the identity provider" or "Your email at the identity provider is not the email of your Mothtrap account" | The person confirmed with another account than the logged-in one. If it is the correct account of the same person, run `docker exec mothtrap mothtrap user:sso <email>`. If the email changed, add `--email=<new address>`. |
| **Log in with another account** shows the last account again. | Click **Restart login** next to the name (Keycloak), or log out at the provider first. |
| "Need admin approval" at Microsoft | The app needs the consent of an administrator. Read [Microsoft Entra ID](#microsoft-entra-id). |
| `user:sso` gives `email_in_use`. | Another account has the email. Read [A person with two accounts](#a-person-with-two-accounts). |
| "This invitation is for another email address" | The person used another account at the provider. If the person has only that account, make an invitation for its email. |
| "The identity provider did not ask you to log in again" | The provider used its open session. Log out at the provider, then confirm again. |
| "The identity provider does not send the claim auth_time" | Add the claim to the ID token at the provider. Read [The confirmation before a sensitive page](#the-confirmation-before-a-sensitive-page). |
| "You have no access" | Run `docker exec mothtrap mothtrap user:list` first. If the person has an account with another email, run `user:sso old@example.com --email=new@example.com`, and do not invite the person. If the person has no account, invite the person on the Members page, or add the domain to `OIDC_ALLOWED_DOMAINS`. |
| The log says that the ID token expired. | The clock of the server is wrong. Synchronize it with NTP. |
| "This login is too old" | The person was at the provider for more than 30 minutes, or opened Mothtrap at another address than `APP_URL`. |
