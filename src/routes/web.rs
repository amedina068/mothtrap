use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::Method;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{
    dashboard, first_event, home, invitations, member_invitations, members, project_keys, project_settings, projects,
    releases, session, setup,
};
use crate::http::middleware::{flash_session_end, require_password_confirmation};

pub fn routes(route: &mut Router) {
    route.get("/", home::show);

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
    });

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
            route.any("/dashboard", dashboard::show);
            route.get("/projects", projects::index);
            route.get("/projects/create", projects::create);
            route.post("/projects", projects::store);

            // One project. A project of another organization answers 404, the same as a missing
            // project. A key or an environment of another project also answers 404.
            route.prefix("/projects/{project}").group(|route| {
                route.get("/", projects::show);
                route.delete("/", project_settings::destroy);

                // The first-run page: the DSN, the SDK snippets and a test command. It polls until
                // the first event arrives.
                route.get("/first-event", first_event::show);

                route.get("/releases", releases::index);

                route.get("/keys", project_keys::index);
                route.post("/keys", project_keys::store);
                route.patch("/keys/{key}", project_keys::update);
                route.post("/keys/{key}/rotate", project_keys::rotate);
                route.middleware(require_password_confirmation).group(|route| {
                    route.post("/keys/{key}/reveal", project_keys::reveal);
                });

                route.get("/settings", project_settings::edit);
                route.patch("/settings", project_settings::update);
                route.patch("/environments/{environment}", project_settings::environment);
            });

            route.get("/members", members::index);
            route.post("/members/invitations", member_invitations::store);
            route.delete("/members/invitations/{invitation}", member_invitations::destroy);
            route.patch("/members/{member}", members::update);
            route.delete("/members/{member}", members::destroy);
        });
    });

    route.fallback(async || laravel::abort(404));
}
