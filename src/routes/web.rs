use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::Method;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{
    dashboard, home, invitations, issue_comments, issue_states, issues, member_invitations, members, projects, session,
    setup,
};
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

            route.get("/projects/{project}/issues", issues::index);
            route.post("/projects/{project}/issues/bulk", issue_states::bulk);
            route.get("/projects/{project}/issues/{issue}", issues::show);
            route.post("/projects/{project}/issues/{issue}/status", issue_states::status);
            route.post("/projects/{project}/issues/{issue}/assignee", issue_states::assignee);
            route.post("/projects/{project}/issues/{issue}/comments", issue_comments::store);

            route.get("/members", members::index);
            route.post("/members/invitations", member_invitations::store);
            route.delete("/members/invitations/{invitation}", member_invitations::destroy);
            route.patch("/members/{member}", members::update);
            route.delete("/members/{member}", members::destroy);
        });
    });

    route.fallback(async || laravel::abort(404));
}
