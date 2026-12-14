use laravel::cookie::EncryptCookies;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::{SecurityHeaders, SpoofMethods, TokenMismatch, TrustHosts};
use laravel::prelude::*;
use laravel::validation::PasswordRule;
use laravel::{Application, inertia, model};

use crate::http::middleware::{HandleInertiaRequests, encrypt_history, redirect_to_setup, share_appearance};
use crate::ingest::Ingest;
use crate::ingest::http::except_ingest::ExceptIngest;
use crate::models::User;
use crate::{routes, view};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_services(|app| {
            let rule = password_rule(app.config().app.env.is_production());
            app.instance(rule);
            app.singleton(async |app| Ingest::from_config(app.config()).await);
        })
        .with_ticks(|ticks, _| {
            // The ingest worker writes the spooled events to the database. Each run writes until
            // the spool is empty, and runs one last time at shutdown.
            ticks
                .every(50.milliseconds(), async |ingest: Inject<Ingest>| {
                    ingest.run_worker().await
                })
                .name(crate::ingest::WORKER_TICK)
                .when(|host| host.is_server())
                .immediately()
                .run_on_shutdown();
            ticks
                .every(5.seconds(), async |ingest: Inject<Ingest>| ingest.refresh_keys().await)
                .name(crate::ingest::KEYS_TICK)
                .when(|host| host.is_server());
        })
        .with_views(|views, _| {
            views.minijinja(view::register);
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .routes(routes::ingest::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            // The frontend writes these cookies, so they stay plain text.
            middleware.replace(EncryptCookies::except(["appearance", "sidebar_state"]));

            // NGINX and Caddy in the container connect from the loopback. The ingest reads the
            // client address of `X-Forwarded-For` from them, as the PHP app did.
            middleware.trust_proxies(["127.0.0.0/8", "::1"]);

            // The SDKs send events with the host of their DSN and with any body. The host check
            // and the method spoofing (which reads form bodies) skip the ingest routes. The order
            // stays: SecurityHeaders, TrustHosts, SpoofMethods, then the other global middleware.
            middleware
                .remove::<SecurityHeaders>()
                .remove::<TrustHosts>()
                .remove::<SpoofMethods>()
                .prepend(ExceptIngest(SpoofMethods))
                .prepend(ExceptIngest(TrustHosts::new()))
                .prepend(SecurityHeaders);

            middleware.web(|web| {
                web.append(share_appearance)
                    .append(inertia::middleware(HandleInertiaRequests))
                    .append(encrypt_history)
                    .append(redirect_to_setup);
            });
        })
        .with_errors(|errors, _| {
            // The React app shows "Reload page" for a 419, as Laravel PHP answers an expired form.
            errors.status::<TokenMismatch>(419);
        })
}

pub fn create() -> Application {
    configure().create()
}

/// The password rules of each form, as `Password::default()` in the PHP app: strict in production,
/// and no extra rule in other environments.
fn password_rule(production: bool) -> PasswordRule {
    if production {
        PasswordRule::min(12).letters().mixed_case().numbers().symbols()
    } else {
        PasswordRule::min(1)
    }
}
