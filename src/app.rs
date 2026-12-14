use laravel::cookie::EncryptCookies;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::TokenMismatch;
use laravel::validation::PasswordRule;
use laravel::{Application, inertia, model};

use crate::http::error_pages;
use crate::http::middleware::{HandleInertiaRequests, encrypt_history, redirect_to_setup, security, share_appearance};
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
        .with_config(|config, env| {
            crate::mail::smtp::configure_mail(&mut config.mail, env);
        })
        .with_services(|app| {
            let rule = password_rule(app.config().app.env.is_production());
            app.instance(rule);
            crate::mail::smtp::register(app);
        })
        .with_views(|views, _| {
            views.minijinja(view::register);
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes).api(routes::api::routes).health("/up");
        })
        .with_middleware(|middleware, config| {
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
            error_pages::configure(errors);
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
