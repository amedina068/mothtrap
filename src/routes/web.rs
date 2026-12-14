use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::Method;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{alert_rules, channels, dashboard, home, projects, session, setup};
use crate::http::middleware::flash_session_end;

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

    route.middleware(flash_session_end).group(|route| {
        route.middleware(Authenticate).group(|route| {
            route.post("/logout", session::destroy);
            route.any("/dashboard", dashboard::show);
            route.get("/projects", projects::index);

            // The notification channels of the organization, and the alert rules of a project.
            route.get("/channels", channels::index);
            route.post("/channels", channels::store);
            route.patch("/channels/{channel}", channels::update);
            route.delete("/channels/{channel}", channels::destroy);
            route
                .middleware(Throttle::per_minute(10).bucket("channel-test"))
                .group(|route| {
                    route.post("/channels/{channel}/test", channels::test);
                });

            route.get("/projects/{project}/alerts", alert_rules::index);
            route.post("/projects/{project}/alerts", alert_rules::store);
            route.patch("/projects/{project}/alerts/{rule}", alert_rules::update);
            route.delete("/projects/{project}/alerts/{rule}", alert_rules::destroy);
        });
    });

    route.fallback(async || laravel::abort(404));
}
