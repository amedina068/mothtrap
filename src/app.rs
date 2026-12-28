use laravel::cookie::EncryptCookies;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::{SpoofMethods, TokenMismatch};
use laravel::prelude::*;
use laravel::{inertia, model};

use crate::config::env_names;
use crate::config::mothtrap::Mothtrap;
use crate::http::error_pages;
use crate::http::middleware::{HandleInertiaRequests, encrypt_history, redirect_to_setup, security, share_appearance};
use crate::ingest::Ingest;
use crate::ingest::http::except_ingest::ExceptIngest;
use crate::models::User;
use crate::services::heartbeats;
use crate::services::local_rate_limit::LocalRateLimits;
use crate::services::password_rules;
use crate::services::proxy_trust::ProxyTrust;
use crate::services::sso;
use crate::{routes, view};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_config(|config, _| {
            crate::mail::services::configure(&mut config.mail);
            sso::configure(&config.app.url, &mut config.social);
        })
        .with_services(|app| {
            crate::mail::services::register(app);
            app.instance(password_rules::rule(app.config().app.env.is_production()));
            app.instance(LocalRateLimits::default());
            app.instance(ProxyTrust::default());
            app.singleton(async |app| Ingest::from_config(app.config()).await);

            let discovery = sso::Discovery::default();
            app.social().extend(sso::PROVIDER, {
                let discovery = discovery.clone();
                move |config| sso::Oidc::new(discovery, config)
            });
            app.instance(discovery);
        })
        .with_ticks(|ticks, _| {
            // The ingest worker writes the spooled events to the database. Each run writes until
            // the spool is empty, and runs one last time at shutdown.
            ticks
                .every(50.milliseconds(), async |ingest: Inject<Ingest>| {
                    ingest.run_worker().await;
                })
                .name(crate::ingest::WORKER_TICK)
                .when(laravel::foundation::Host::is_server)
                .immediately()
                .run_on_shutdown();
            ticks
                .every(5.seconds(), async |ingest: Inject<Ingest>| ingest.refresh_keys().await)
                .name(crate::ingest::KEYS_TICK)
                .when(laravel::foundation::Host::is_server);
            // The counts that a storm keeps in memory. The stop signal of the process writes them at
            // once, because the ticks of a shutdown do not run when a request is open for too long.
            ticks
                .every(24.hours(), async |ingest: Inject<Ingest>| {
                    Ingest::watch_stop(&ingest.into());
                })
                .name(crate::ingest::STOP_TICK)
                .when(laravel::foundation::Host::is_server)
                .immediately();
            ticks
                .every(2.seconds(), async |ingest: Inject<Ingest>| ingest.flush_counts().await)
                .name(crate::ingest::COUNTS_TICK)
                .when(laravel::foundation::Host::is_server)
                .run_on_shutdown();
            ticks
                .every(2.seconds(), async |ingest: Inject<Ingest>| ingest.flush_losses().await)
                .name(crate::ingest::LOSSES_TICK)
                .when(laravel::foundation::Host::is_server)
                .run_on_shutdown();
            // One time at start: `doctor` then knows that the first heartbeats are still to come.
            ticks
                .every(3650.days(), async || {
                    if let Err(error) = heartbeats::server_started().await {
                        tracing::debug!(error = %format_args!("{error:#}"), "The app cannot record its start.");
                    }
                })
                .name("server-started")
                .when(laravel::foundation::Host::is_server)
                .immediately();
            // The server, the queue worker and the long-running commands log the old variable
            // names one time, at start.
            ticks
                .every(1.hours(), async || warn_old_env_names())
                .name("old-env-names")
                .immediately();
            ticks
                .every(1.hours(), async || warn_sso_setup())
                .name("sso-setup")
                .when(laravel::foundation::Host::is_server)
                .immediately();
        })
        .with_views(|views, _| {
            views.minijinja(view::register);
        })
        .with_routing(|routing, config| {
            let settings = config.section::<Mothtrap>();
            let (api_limit, mcp_admin) = (settings.api_rate_limit.get(), settings.mcp_admin_enabled);

            routing
                .web(routes::web::routes)
                .api(move |route| routes::api::routes(route, api_limit))
                .routes(routes::ingest::routes)
                .routes(routes::integrations::routes)
                .routes(move |route| routes::mcp::routes(route, mcp_admin))
                .health("/up");
        })
        .with_middleware(|middleware, config| {
            // The SDKs send bodies that are compressed or are not forms, so the method spoofing
            // (which reads form bodies) skips the ingest routes. `security::configure` then puts
            // the host check in front of it.
            middleware.remove::<SpoofMethods>().prepend(ExceptIngest(SpoofMethods));

            security::configure(middleware, config);

            // The frontend writes these cookies, so they stay plain text.
            middleware.replace(EncryptCookies::except(["appearance", "sidebar_state"]));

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
            // An invalid form flashes its fields to the session as old input. The framework
            // never flashes the password fields. These fields are secrets too: the password
            // reset token, the setup token, the two-factor codes, the user code of a device
            // login, the Linear API key, the Telegram bot token, the PagerDuty integration key and the
            // URL of a chat or webhook channel. A name matches a top-level field only. A nested
            // field needs dot notation.
            errors.dont_flash([
                "token",
                "code",
                "user_code",
                "recovery_code",
                "api_key",
                "bot_token",
                "routing_key",
                "url",
            ]);
            error_pages::configure(errors);
        })
}

/// The application for one command of the binary, the first argument of the process. `migrate`
/// gets SQLite connections with no foreign keys (`config::database`). The
/// tests run `migrate` in their own process, so they keep the check.
pub fn for_command(app: ApplicationBuilder, command: Option<&str>) -> ApplicationBuilder {
    if command != Some("migrate") {
        return app;
    }

    app.with_config(|config, _| crate::config::without_foreign_keys(config))
}

pub fn create() -> Application {
    configure().create()
}

/// Logs one warning when a variable has its old `RUSTYBAR_*` name, one time in each process.
fn warn_old_env_names() {
    static WARNED: std::sync::Once = std::sync::Once::new();

    WARNED.call_once(|| {
        if let Some(message) = env_names::warning(&laravel::config().section::<Mothtrap>().old_env_names) {
            tracing::warn!("{message}");
        }
    });
}

/// Logs one warning at start when the variables of single sign-on have a fault. The server starts,
/// and the password login works.
fn warn_sso_setup() {
    static WARNED: std::sync::Once = std::sync::Once::new();

    WARNED.call_once(|| {
        if let Some(message) = sso::warning(&sso::setup()) {
            tracing::warn!("{message}");
        }
    });
}
