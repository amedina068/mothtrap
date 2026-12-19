//! The GitHub and Linear records of the e2e seed. The suite makes no call to GitHub or Linear: the
//! seed writes the rows that the jobs and the webhook write, with the actions of the app where an
//! action exists.
//!
//! - A GitHub App on github.com with a private key that does not parse, so a page that asks GitHub
//!   for a token fails before it opens a connection. Its webhook is not active.
//! - An installation of "Example Inc", and the repository link `acme/shop` of "Storefront".
//! - The release `shop@4.2.0` with a commit, two deploys, their scan states and two source
//!   maps.
//! - One JavaScript issue of that release with source-mapped frames, two suspect commits, the four
//!   commit references (push, pull request, deploy scan and one push before the issue had a
//!   release) and a GitHub and a Linear ticket.

use laravel::db::{self, Json, values};
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::actions::issues::{commits, tickets};
use crate::console::e2e::issue_with_event_on;
use crate::integrations::github::suspects::{CachedCommit, Suspect};
use crate::jobs::scan_release_commits::NO_PREVIOUS;
use crate::models::{
    CommitRef, Credentials, GithubApp, GithubInstallation, Issue, IssueId, Organization, Project, ProjectRepository,
    ReferenceSource, SuspectReason, User,
};
use crate::services::{code_links, suspect_commits};
use crate::support::utc;

/// The release of the issue, with the commit of its deploys.
pub const RELEASE: &str = "shop@4.2.0";

const RELEASE_SHA: &str = "b82e440a71561d94bc883bb531ef7f2e8fad1ca6";
const REFERENCED_SHA: &str = "1273a15d8b9e6d9e8479813555cef3e8d8a83b1b";
const PUSH_SHA: &str = "45df58f2ce359e307d6d2e08cf3eadecccc2dd71";
const SCAN_SHA: &str = "05fd318ad9115d7395b51bc3f80181e115006629";
const PULL_SHA: &str = "018b78bcdc16f1bb2338d3b685955eba7cc4e58c";
const SUSPECT_SHAS: [&str; 2] = [
    "7b823ebd1843bd6ae562ec38c474b4ec33c7593d",
    "12fb7d9711a30957178aa2242db9aa0ed3295f9f",
];

/// The pull request of [`PULL_SHA`], and the number of the GitHub ticket.
const PULL_REQUEST: i64 = 57;

/// The bundle that the browser loaded.
const BUNDLE: &str = "https://shop.example.com/build/assets/app-3f9c2a1b.js";

/// The ids that `github-integration.spec.ts` reads.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubFixtures {
    /// The JavaScript issue with every GitHub record.
    pub issue: IssueId,
    /// The release of the issue.
    pub release_id: i64,
    pub release: &'static str,
    pub release_sha: &'static str,
}

/// Writes the GitHub and Linear records for the Storefront project of the organization.
pub async fn seed(organization: &Organization, owner: &User, storefront: &Project) -> laravel::Result<GithubFixtures> {
    let app = create!(GithubApp {
        web_url: "https://github.com",
        api_url: "https://api.github.com",
        app_id: 4242,
        slug: "mothtrap-e2e",
        client_id: "Iv23liE2eClient",
        owner_login: "acme",
        owner_type: "Organization",
        credentials: GithubApp::encrypt_credentials(&Credentials {
            private_key: "not a key: the e2e seed makes no GitHub call".to_owned(),
            client_secret: "e2e-client-secret".to_owned(),
            webhook_secret: "e2e-webhook-secret".to_owned(),
        })?,
        webhook_active: false,
    })
    .await?;
    let installation = create!(GithubInstallation {
        github_app_id: app.id,
        organization_id: organization.id,
        installation_id: 777,
        account_login: "acme",
        account_type: "Organization",
        repository_selection: "selected",
    })
    .await?;
    let link = create!(ProjectRepository {
        project_id: storefront.id,
        provider: "github",
        web_url: "https://github.com",
        owner: "acme",
        name: "shop",
        default_branch: "main",
        strip_prefixes: Json(Vec::<String>::new()),
        github_repository_id: Some(9_001),
        github_installation_id: Some(installation.id),
    })
    .await?;

    let release_id = release(storefront).await?;
    deploys(storefront, release_id).await?;
    source_maps(storefront, release_id).await?;

    let issue = javascript_issue(storefront).await?;
    suspects(&issue, &link).await?;
    references(storefront, &issue, &link).await?;

    for url in [
        format!("https://github.com/acme/shop/issues/{PULL_REQUEST}"),
        "https://linear.app/acme/issue/ENG-42".to_owned(),
    ] {
        tickets::link(storefront, issue.id, owner, &url).await?;
    }

    Ok(GithubFixtures {
        issue: issue.id,
        release_id,
        release: RELEASE,
        release_sha: RELEASE_SHA,
    })
}

/// The release with the commit of its deploys, as the worker writes it for a deploy.
async fn release(project: &Project) -> laravel::Result<i64> {
    let now = utc::now();

    db::table("releases")
        .insert_get_id(
            values! {
                project_id: project.id,
                version: RELEASE,
                commit_sha: RELEASE_SHA,
                commit_source: "deploy",
                commit_repository: "acme/shop",
                released_at: now,
                created_at: now,
                updated_at: now,
            },
            "id",
        )
        .await
}

/// A deploy to staging, then to production. Staging is the first deploy of its environment.
/// Production is the newest, and its scan resolved one issue.
async fn deploys(project: &Project, release_id: i64) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let deploys = [
        ("staging", 7_200, "no_previous", Some(NO_PREVIOUS)),
        ("production", 3_600, "done", None),
    ];

    for (environment, age, status, detail) in deploys {
        let at = utc::civil(Timestamp::from_second(now.as_second() - age)?);
        let done = status == "done";
        let deploy_id: i64 = db::table("deploys")
            .insert_get_id(
                values! {
                    project_id: project.id,
                    release_id: release_id,
                    client_id: laravel::str::uuid(),
                    environment: environment,
                    commit_sha: RELEASE_SHA,
                    commit_repository: "acme/shop",
                    name: "Envoyer",
                    url: "https://envoyer.io/projects/1/deployments/1",
                    deployed_at: at,
                    created_at: at,
                },
                "id",
            )
            .await?;

        db::table("deploy_commit_scans")
            .insert(values! {
                deploy_id: deploy_id,
                project_id: project.id,
                status: status,
                commits: if done { 4_i64 } else { 0 },
                resolved: i64::from(done),
                detail: detail,
                created_at: at,
                checked_at: at,
            })
            .await?;
    }

    Ok(())
}

/// Two source map rows. The list reads only the rows, so the seed writes no file.
async fn source_maps(project: &Project, release_id: i64) -> laravel::Result<()> {
    let now = utc::now();
    let maps = [
        (
            "app-3f9c2a1b.js",
            Some("c7a1f3e2-1b4d-4e5f-8a9b-0c1d2e3f4a5b"),
            482_113_i64,
        ),
        ("vendor-91d0e4c7.js", None, 1_204_337),
    ];

    for (file, debug_id, size) in maps {
        db::table("source_maps")
            .insert(values! {
                project_id: project.id,
                release_id: release_id,
                name: format!("~/build/assets/{file}.map"),
                source_file: format!("~/build/assets/{file}"),
                debug_id: debug_id,
                sha256: ::hex::encode(Sha256::digest(file.as_bytes())),
                size: size,
                created_at: now,
                updated_at: now,
            })
            .await?;
    }

    Ok(())
}

/// A JavaScript error whose frames the worker symbolicated: the original files are in
/// `filename`, the bundle URL is in `abs_path`, and the minified frames are in `raw_stacktrace`.
/// The issue has no release at first, so the first push only references it.
async fn javascript_issue(project: &Project) -> laravel::Result<Issue> {
    let frame = |file: &str, function: &str, line: i64, column: i64| {
        json!({
            "filename": file,
            "abs_path": BUNDLE,
            "function": function,
            "lineno": line,
            "colno": column,
            "in_app": true,
        })
    };
    let minified = |function: &str, column: i64| {
        json!({
            "filename": BUNDLE,
            "abs_path": BUNDLE,
            "function": function,
            "lineno": 1,
            "colno": column,
            "in_app": true,
        })
    };
    let id = issue_with_event_on(
        project,
        "TypeError: Cannot read properties of undefined (reading 'total')",
        "javascript",
        RELEASE,
        json!({
            "exception": { "values": [{
                "type": "TypeError",
                "value": "Cannot read properties of undefined (reading 'total')",
                "stacktrace": { "frames": [
                    frame("resources/js/pages/Checkout.tsx", "submitOrder", 88, 17),
                    frame("resources/js/lib/cart.ts", "cartTotal", 42, 9),
                ] },
                "raw_stacktrace": { "frames": [
                    minified("a", 1_200),
                    minified("n", 48_213),
                ] },
            }] },
        }),
    )
    .await?;

    let mut issue = Issue::find_or_fail(id).await?;
    update!(issue {
        last_release: None::<String>
    })
    .await?;

    Ok(issue)
}

/// The suspect commits that `FindSuspectCommits` saves after a lookup.
async fn suspects(issue: &Issue, link: &ProjectRepository) -> laravel::Result<()> {
    let committed = laravel::now().timestamp();
    let commit = |sha: &str, message: &str, login: &str| CachedCommit {
        sha: sha.to_owned(),
        message: message.to_owned(),
        author_name: format!("{login} example"),
        author_login: Some(login.to_owned()),
        committed_at: Some(committed),
    };
    let reason = |kind: &str, path: &str, line: Option<u32>, release: Option<&str>| SuspectReason {
        kind: kind.to_owned(),
        path: path.to_owned(),
        line,
        release: release.map(str::to_owned),
    };
    let cart = "resources/js/lib/cart.ts";
    let checkout = "resources/js/pages/Checkout.tsx";

    suspect_commits::save_found(
        issue,
        link,
        vec![
            Suspect {
                commit: commit(SUSPECT_SHAS[0], "Read the total from the cart summary", "ada"),
                file_path: cart.to_owned(),
                line: Some(42),
                reasons: vec![
                    reason("release_diff", cart, None, Some(RELEASE)),
                    reason("blame", cart, Some(42), None),
                ],
                points: 8,
            },
            Suspect {
                commit: commit(SUSPECT_SHAS[1], "Move the checkout form to TypeScript", "lin"),
                file_path: checkout.to_owned(),
                line: None,
                reasons: vec![reason("release_diff", checkout, None, Some(RELEASE))],
                points: 4,
            },
        ],
    )
    .await
}

/// The commit references, in the order that the webhook and the deploy scan write them:
///
/// 1. A push before the issue had a release: the activity row `commit_referenced` only.
/// 2. A push to the default branch: "resolved in the next release".
/// 3. The deploy scan of release R: the issue moves to "resolved in R".
/// 4. A merged pull request: the issue is resolved, so only the reference is saved.
async fn references(project: &Project, issue: &Issue, link: &ProjectRepository) -> laravel::Result<()> {
    let commit = |sha: &str, message: &str, source: ReferenceSource, pull_request: Option<i64>| CommitRef {
        repository: "acme/shop".to_owned(),
        sha: sha.to_owned(),
        url: code_links::commit_url(link, sha).unwrap_or_default(),
        message: message.to_owned(),
        author_login: Some("ada".to_owned()),
        pull_request_number: pull_request,
        source,
    };

    commits::resolve_in_next_release(
        project.id,
        issue.id,
        &commit(
            REFERENCED_SHA,
            "Log the cart before the total",
            ReferenceSource::Push,
            None,
        ),
    )
    .await?;

    let mut current = Issue::find_or_fail(issue.id).await?;
    update!(current {
        last_release: Some(RELEASE.to_owned())
    })
    .await?;

    commits::resolve_in_next_release(
        project.id,
        issue.id,
        &commit(PUSH_SHA, "Guard the cart total", ReferenceSource::Push, None),
    )
    .await?;
    commits::resolve_in_release(
        project.id,
        issue.id,
        &commit(
            SCAN_SHA,
            "Read the total of an empty cart",
            ReferenceSource::DeployScan,
            None,
        ),
        RELEASE,
    )
    .await?;
    commits::resolve_in_next_release(
        project.id,
        issue.id,
        &commit(
            PULL_SHA,
            "Fix the checkout total",
            ReferenceSource::PullRequest,
            Some(PULL_REQUEST),
        ),
    )
    .await?;

    Ok(())
}
