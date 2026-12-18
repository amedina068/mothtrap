//! The writes of the GitHub App of the instance. Only the instance owner calls them.

use laravel::model::create;

use crate::integrations::github::app::Conversion;
use crate::models::{Credentials, GithubApp, UserId};
use crate::support::transaction;

/// Saves the app of a manifest conversion, with its secrets encrypted. A host has one app, so a
/// new app replaces the app of the same host and its installations.
pub async fn save(conversion: Conversion, web_url: &str, api_url: &str, user_id: UserId) -> laravel::Result<GithubApp> {
    let credentials = Credentials {
        private_key: conversion.pem,
        client_secret: conversion.client_secret,
        webhook_secret: conversion.webhook_secret.unwrap_or_default(),
    };
    let encrypted = GithubApp::encrypt_credentials(&credentials)?;
    let owner_type = match conversion.owner.account_type.as_deref() {
        Some("Organization") => "Organization",
        _ => "User",
    };

    let (web_url, api_url) = (web_url.to_owned(), api_url.to_owned());
    let (app_id, slug, client_id, owner_login) = (
        conversion.id,
        conversion.slug,
        conversion.client_id,
        conversion.owner.login,
    );

    transaction::write(async move |_| {
        GithubApp::query()
            .filter(GithubApp::web_url.eq(web_url.as_str()))
            .delete()
            .await?;

        create!(GithubApp {
            web_url,
            api_url,
            app_id,
            slug,
            client_id,
            owner_login,
            owner_type,
            credentials: encrypted,
            webhook_active: false,
            created_by_user_id: Some(user_id),
        })
        .await
    })
    .await
}

/// Removes the app. Its installations go with it, and the repository links keep their typed
/// `owner/name` with no installation.
pub async fn remove(app: &GithubApp) -> laravel::Result<()> {
    GithubApp::query().filter(GithubApp::id.eq(app.id)).delete().await?;

    Ok(())
}
