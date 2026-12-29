use laravel::auth::{Authenticate, RedirectIfAuthenticated, RequireVerifiedEmail};
use laravel::http::Method;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::settings::{agents, appearance, device_authorizations, profile, security, tokens};
use crate::http::handlers::{
    alert_rules, channels, confirm_password, dashboard, discarded_groups, email_verification, first_event, github_apps,
    github_installations, home, integrations, invitations, issue_comments, issue_deletes, issue_states, issue_suspects,
    issue_tickets, issues, jira_integration, linear_integration, login_link, member_invitations, members,
    password_reset, project_keys, project_repositories, project_settings, projects, releases, session, setup,
    shortcut_integration, sso, teams, two_factor, two_factor_challenge,
};
use crate::http::middleware::{flash_session_end, limit_password_checks, require_password};

pub fn routes(route: &mut Router) {
    route.get("/", home::show);

    // The REST API reference. Public, as Scramble served it in the PHP app. The ingest document
    // and the Postman collection are public too.
    route.get("/docs/api", crate::http::handlers::agent_docs::reference);
    route.get("/docs/api.json", crate::http::handlers::agent_docs::openapi);
    route.get(
        "/docs/ingest-v1.json",
        crate::http::handlers::agent_docs::ingest_openapi,
    );
    route.get("/docs/postman.json", crate::http::handlers::agent_docs::postman);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        // The first-run page. It creates the owner, the organization and the first project, and
        // closes when a user exists. No public sign-up: /register goes to setup or answers 404.
        route
            .middleware(Throttle::per_minute(10).bucket("setup"))
            .group(|route| {
                route.get("/setup", setup::show);
                route.post("/setup", setup::store);
                route.on(&[Method::GET, Method::POST], "/register", setup::register);
            });

        route.get("/login", session::create);
        route.post("/login", session::store);

        route.get("/forgot-password", password_reset::create);
        route.post("/forgot-password", password_reset::store);
        route.get("/reset-password/{token}", password_reset::edit);
        route.post("/reset-password", password_reset::update);

        route.get("/two-factor-challenge", two_factor_challenge::create);
        route.post("/two-factor-challenge", two_factor_challenge::store);
    });

    // The login with the identity provider. A logged-in user comes back to the same callback after a
    // confirmation, so the callback has no guest middleware.
    route
        .middleware(Throttle::per_minute(60).bucket("oidc"))
        .group(|route| {
            route
                .get("/auth/oidc/redirect", sso::redirect)
                .middleware(RedirectIfAuthenticated);
            route.get("/auth/oidc/callback", sso::callback);
            route.get("/auth/oidc/failed", sso::failed);
            route.post("/auth/oidc/confirm", sso::confirm).middleware(Authenticate);
        });

    // The one-time login link of the CLI. No guest middleware, as in the PHP app.
    route
        .get("/login/link/{user}/{nonce}", login_link::show)
        .middleware(Throttle::per_minute(10).bucket("login-link"));

    // The invitation link. A guest makes an account, and a logged-in user joins with one click.
    route
        .middleware(Throttle::per_minute(20).bucket("invitations"))
        .group(|route| {
            route.get("/invitations/{token}", invitations::show);
            route.post("/invitations/{token}", invitations::store);
        });

    route.middleware(flash_session_end).group(|route| {
        route.middleware(Authenticate).group(|route| {
            route.post("/logout", session::destroy);

            route.get("/email/verify", email_verification::notice);
            route
                .get("/email/verify/{id}/{hash}", email_verification::verify)
                .middleware(Throttle::per_minute(6).bucket("verification-verify"));
            route
                .post("/email/verification-notification", email_verification::store)
                .middleware(Throttle::per_minute(6).bucket("verification-send"));

            route.get("/user/confirm-password", confirm_password::show);
            route
                .post("/user/confirm-password", confirm_password::store)
                .middleware(limit_password_checks("password"));
            route.get("/user/confirmed-password-status", confirm_password::status);

            route.middleware(require_password).group(|route| {
                route.post("/user/two-factor-authentication", two_factor::enable);
                route.post("/user/confirmed-two-factor-authentication", two_factor::confirm);
                route.delete("/user/two-factor-authentication", two_factor::disable);
                route.get("/user/two-factor-qr-code", two_factor::qr_code);
                route.get("/user/two-factor-secret-key", two_factor::secret_key);
                route.get("/user/two-factor-recovery-codes", two_factor::recovery_codes);
                route.post("/user/two-factor-recovery-codes", two_factor::regenerate_recovery_codes);
            });

            // An unverified user can still correct the email address.
            route.redirect("/settings", "/settings/profile");
            route.get("/settings/profile", profile::edit);
            route.patch("/settings/profile", profile::update);

            route.middleware(RequireVerifiedEmail).group(|route| {
                route.any("/dashboard", dashboard::show);
                route.get("/projects", projects::index);
                route.get("/projects/create", projects::create);
                route.post("/projects", projects::store);

                // One project. A project of another organization answers 404, the same as a missing
                // project. A key or an environment of another project also answers 404.
                route.prefix("/projects/{project}").group(|route| {
                    route.get("/", projects::show);
                    route.delete("/", project_settings::destroy);

                    // The first-run page: the keys, the SDK snippets and a test command. It polls
                    // until the first event arrives.
                    route.get("/first-event", first_event::show);

                    route.get("/releases", releases::index);
                    route.get("/releases/{release}", releases::show);

                    route.get("/keys", project_keys::index);
                    route.post("/keys", project_keys::store);
                    route.patch("/keys/{key}", project_keys::update);
                    route.post("/keys/{key}/rotate", project_keys::rotate);

                    route.get("/settings", project_settings::edit);
                    route.patch("/settings", project_settings::update);
                    route.patch("/access", teams::project_access);
                    route.patch("/environments/{environment}", project_settings::environment);

                    // The groups whose events the ingest discards.
                    route.get("/discarded-groups", discarded_groups::index);
                    route.delete("/discarded-groups/{group}", discarded_groups::destroy);

                    // The repository link of the code links.
                    route.put("/repository", project_repositories::update);
                    route.delete("/repository", project_repositories::destroy);
                });

                route.get("/projects/{project}/issues", issues::index);
                route.post("/projects/{project}/issues/bulk", issue_states::bulk);
                route.delete("/projects/{project}/issues/bulk", issue_deletes::bulk);
                route.get("/projects/{project}/issues/{issue}", issues::show);
                route.delete("/projects/{project}/issues/{issue}", issue_deletes::destroy);
                route.post("/projects/{project}/issues/{issue}/status", issue_states::status);
                route.post("/projects/{project}/issues/{issue}/assignee", issue_states::assignee);
                route.post("/projects/{project}/issues/{issue}/comments", issue_comments::store);
                // The tickets of an issue in GitHub, Linear, Shortcut or Jira. A create calls the tracker, so
                // it has a throttle.
                route
                    .post("/projects/{project}/issues/{issue}/tickets", issue_tickets::store)
                    .middleware(Throttle::per_minute(10).bucket("ticket-create"));
                route.post("/projects/{project}/issues/{issue}/tickets/link", issue_tickets::link);
                route.delete(
                    "/projects/{project}/issues/{issue}/tickets/{ticket}",
                    issue_tickets::destroy,
                );
                route
                    .post("/projects/{project}/issues/{issue}/suspects", issue_suspects::refresh)
                    .middleware(Throttle::per_minute(5).bucket("issue-suspects"));

                route.patch("/organization", members::rename_organization);
                route.get("/members", members::index);
                route.post("/members/invitations", member_invitations::store);
                route.delete("/members/invitations/{invitation}", member_invitations::destroy);
                route.patch("/members/{member}", members::update);
                route.delete("/members/{member}", members::destroy);
                route.post("/teams", teams::store);
                route.patch("/teams/{team}", teams::update);
                route.delete("/teams/{team}", teams::destroy);

                // The notification channels of the organization, and the alert rules of a project.
                route.get("/channels", channels::index);
                route.post("/channels", channels::store);
                route.patch("/channels/{channel}", channels::update);
                route.delete("/channels/{channel}", channels::destroy);
                route.post("/channels/{channel}/rules", channels::add_to_rules);
                route
                    .post("/channels/{channel}/test", channels::test)
                    .middleware(Throttle::per_minute(10).bucket("channel-test"));

                // The GitHub App of the instance (the instance owner) and the GitHub installations
                // of the organization (an owner or an admin).
                route.get("/integrations", integrations::index);
                route.post("/integrations/github/app", github_apps::store);
                route.get("/integrations/github/app/create", github_apps::create);
                route.get("/integrations/github/app/callback", github_apps::callback);
                route.delete("/integrations/github/app/{app}", github_apps::destroy);
                route.get(
                    "/integrations/github/installations/create",
                    github_installations::create,
                );
                route.get("/integrations/github/setup", github_installations::store);
                route.delete(
                    "/integrations/github/installations/{installation}",
                    github_installations::destroy,
                );
                // The Linear key of the organization (an owner or an admin). A save calls Linear.
                route
                    .post("/integrations/linear", linear_integration::store)
                    .middleware(Throttle::per_minute(10).bucket("linear-key"));
                route
                    .patch("/integrations/linear", linear_integration::update)
                    .middleware(Throttle::per_minute(10).bucket("linear-key"));
                route.delete("/integrations/linear", linear_integration::destroy);
                // The Shortcut token of the organization, with the same rules.
                route
                    .post("/integrations/shortcut", shortcut_integration::store)
                    .middleware(Throttle::per_minute(10).bucket("shortcut-token"));
                route
                    .patch("/integrations/shortcut", shortcut_integration::update)
                    .middleware(Throttle::per_minute(10).bucket("shortcut-token"));
                route.delete("/integrations/shortcut", shortcut_integration::destroy);
                // The Jira site, email and token of the organization, with the same rules.
                route
                    .post("/integrations/jira", jira_integration::store)
                    .middleware(Throttle::per_minute(10).bucket("jira-token"));
                route
                    .patch("/integrations/jira", jira_integration::update)
                    .middleware(Throttle::per_minute(10).bucket("jira-token"));
                route.delete("/integrations/jira", jira_integration::destroy);

                route.get("/projects/{project}/alerts", alert_rules::index);
                route.post("/projects/{project}/alerts", alert_rules::store);
                route.post("/projects/{project}/channels/{channel}", channels::use_in_project);
                route
                    .post("/projects/{project}/channels/{channel}/test", channels::test_in_project)
                    .middleware(Throttle::per_minute(10).bucket("channel-test"));
                route.patch("/projects/{project}/alerts/{rule}", alert_rules::update);
                route.delete("/projects/{project}/alerts/{rule}", alert_rules::destroy);

                route
                    .get("/settings/security", security::edit)
                    .middleware(require_password);
                route
                    .put("/settings/password", security::update)
                    .middleware(limit_password_checks("current_password"));
                // The API tokens of the user. A new token shows its value one time.
                route.middleware(require_password).group(|route| {
                    route.get("/settings/tokens", tokens::index);
                    route
                        .post("/settings/tokens", tokens::store)
                        .middleware(Throttle::per_minute(10).bucket("token-create"));
                    route.delete("/settings/tokens/{token}", tokens::destroy);
                    route.get("/settings/agents", agents::index);
                    route
                        .post("/settings/agents", agents::store)
                        .middleware(Throttle::per_minute(10).bucket("token-create"));
                });
                // The approval page of the device login of the client CLI. A wrong user code
                // counts in a limit of each user.
                route.middleware(require_password).group(|route| {
                    route.get("/device", device_authorizations::show);
                    route
                        .put("/device", device_authorizations::update)
                        .middleware(Throttle::per_minute(10).bucket("device-approve"));
                    route
                        .delete("/device", device_authorizations::destroy)
                        .middleware(Throttle::per_minute(10).bucket("device-approve"));
                });
                route.get("/settings/appearance", appearance::edit);
                route
                    .delete("/settings/profile", profile::destroy)
                    .middleware(limit_password_checks("password"));
            });
        });
    });

    route.fallback(async || laravel::abort(StatusCode::NOT_FOUND));
}
