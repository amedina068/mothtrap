use std::sync::{Arc, Mutex};

use app::actions::create_project::create_project;
use app::actions::last_owner::{self, LAST_OWNER};
use app::models::{Issue, Level, Organization, OrganizationInvitation, OrganizationUser, Project, Role, User};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

/// An organization "Acme" with one project and a user of the given role.
async fn workspace(role: Role) -> laravel::Result<(User, Project, Organization)> {
    let organization = organization("Acme").await?;
    let user = member_of(&organization, role).await?;
    let project = create_project(&organization, "Checkout", None).await?;

    Ok((user, project, organization))
}

async fn organization(name: &str) -> laravel::Result<Organization> {
    create!(Organization {
        name,
        slug: name.to_lowercase(),
    })
    .await
}

async fn member_of(organization: &Organization, role: Role) -> laravel::Result<User> {
    let user = User::factory().create().await?;

    create!(OrganizationUser {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;

    Ok(user)
}

async fn invitation(organization: &Organization, email: &str) -> laravel::Result<OrganizationInvitation> {
    create!(OrganizationInvitation {
        organization_id: organization.id,
        email,
        role: Role::Member,
        token_hash: OrganizationInvitation::hash_token(&OrganizationInvitation::new_token()),
        expires_at: laravel::now().plus(7.days()),
    })
    .await
}

async fn issue(project: &Project, assignee: &User) -> laravel::Result<Issue> {
    create!(Issue {
        project_id: project.id,
        fingerprint: OrganizationInvitation::new_token(),
        title: "TypeError",
        level: Level::Error,
        assigned_user_id: assignee.id,
        first_seen: laravel::now(),
        last_seen: laravel::now(),
    })
    .await
}

async fn role_of(organization: &Organization, user: &User) -> laravel::Result<Option<Role>> {
    OrganizationUser::role_of(organization.id, user.id).await
}

#[laravel::test]
async fn the_members_page(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;
    invitation(&organization, "new@example.com").await?;

    app.get("/members")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("members/Index")
        .has_count("members", 1)
        .equals("members.0.role", "admin")
        .equals("members.0.email", &user.email)
        .has("members.0.joined_at")
        .equals("invitations.0.email", "new@example.com")
        .equals("invitations.0.role", "member")
        .equals("invitations.0.expired", false)
        .equals("roles", json!(["owner", "admin", "member"]))
        .equals("can.manage", true)
        .equals("can.manageOwners", false);

    Ok(())
}

/// Only an owner or an admin sees the member emails and the open invitations. A member sees the
/// names and the roles.
#[laravel::test]
async fn a_member_sees_no_member_email(app: Application) -> laravel::Result<()> {
    let (admin, _, organization) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;
    invitation(&organization, "new@example.com").await?;

    let page = app
        .get("/members")
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia();
    page.has_count("members", 2)
        .each("members", |row| {
            row.has("id").has("name").has("role").has("joined_at").missing("email")
        })
        .has_count("invitations", 0)
        .equals("can.manage", false);
    let props = serde_json::to_string(&page.page().props)?;
    assert!(!props.contains(&admin.email), "The member page leaks an email.");
    assert!(
        !props.contains("new@example.com"),
        "The member page leaks an invitation."
    );

    app.get("/members")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .satisfies("members", |members: Vec<serde_json::Value>| {
            members.iter().any(|row| row["email"] == member.email.as_str())
        })
        .equals("invitations.0.email", "new@example.com");

    Ok(())
}

#[laravel::test]
async fn an_owner_still_reads_the_emails_on_the_members_page(app: Application) -> laravel::Result<()> {
    let organization = organization("Acme").await?;
    let owner = member_of(&organization, Role::Owner).await?;
    let admin = member_of(&organization, Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;

    app.get("/members").acting_as(&owner).await.assert_inertia().satisfies(
        "members",
        |members: Vec<serde_json::Value>| {
            let mut emails: Vec<String> = members
                .iter()
                .map(|row| row["email"].as_str().unwrap().to_owned())
                .collect();
            let mut expected = vec![owner.email.clone(), admin.email.clone(), member.email.clone()];
            emails.sort();
            expected.sort();
            emails == expected
        },
    );

    Ok(())
}

#[laravel::test]
async fn an_owner_renames_the_organization(app: Application) -> laravel::Result<()> {
    let (owner, _, organization) = workspace(Role::Owner).await?;
    let other = self::organization("Other").await?;

    app.patch("/organization")
        .acting_as(&owner)
        .from("/members")
        // The name goes into the subject of the invitation mail, so it is one visible line.
        .form([("name", "  Acme\r\nShop\u{202E}\u{0} ")])
        .await
        .assert_redirect_to("/members");

    let renamed = Organization::find(organization.id).await?.expect("the organization");
    assert_eq!(renamed.name, "Acme Shop");
    assert_eq!(renamed.slug, organization.slug, "the paths of the API keep the slug");
    assert_eq!(Organization::find(other.id).await?.expect("the other").name, "Other");

    for name in [String::new(), "\u{202E}\n".to_owned(), "x".repeat(256)] {
        app.patch("/organization")
            .acting_as(&owner)
            .from("/members")
            .form([("name", name)])
            .await
            .assert_invalid(&["name"]);
    }

    Ok(())
}

#[laravel::test]
async fn only_an_owner_renames_the_organization(app: Application) -> laravel::Result<()> {
    let (_, _, organization) = workspace(Role::Owner).await?;

    for role in [Role::Admin, Role::Member] {
        let user = member_of(&organization, role).await?;
        app.patch("/organization")
            .acting_as(&user)
            .form([("name", "Taken")])
            .await
            .assert_forbidden();
    }
    app.patch("/organization")
        .form([("name", "Taken")])
        .await
        .assert_redirect_to("/login");
    assert_eq!(Organization::find(organization.id).await?.expect("one").name, "Acme");

    Ok(())
}

#[laravel::test]
async fn the_members_page_needs_a_login_and_an_organization(app: Application) -> laravel::Result<()> {
    app.get("/members").await.assert_redirect_to("/login");

    let loner = User::factory().create().await?;
    app.get("/members").acting_as(&loner).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn an_admin_makes_an_invitation_link(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;

    let page = app
        .post("/members/invitations")
        .acting_as(&user)
        .from("/members")
        .form([("email", "Dev@Example.com"), ("role", "member")])
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia();
    page.flash("invitation.email", "dev@example.com");

    let invitation = OrganizationInvitation::query().sole().await?;
    assert_eq!(invitation.email, "dev@example.com");
    assert_eq!(invitation.organization_id, organization.id);
    assert_eq!(invitation.role, Role::Member);
    assert_eq!(invitation.invited_by_user_id, Some(user.id));
    assert_eq!(invitation.token_hash.len(), 64);

    // The link holds the token, and the table holds only its hash.
    let flash = &page.page().flash["invitation"];
    let url = flash["url"].as_str().unwrap();
    let token = url.rsplit('/').next().unwrap();
    assert_eq!(token.len(), 48);
    assert!(token.chars().all(|c| c.is_ascii_alphanumeric()));
    assert_eq!(OrganizationInvitation::hash_token(token), invitation.token_hash);
    assert_eq!(url, format!("http://localhost/invitations/{token}"));

    // The page shows the expiry of the server, 7 days from now.
    assert_eq!(flash["expires_at"], invitation.expires_at.format("%Y-%m-%dT%H:%M:%SZ"));
    let seconds = invitation.expires_at.as_second() - laravel::now().timestamp().as_second();
    assert!((7 * 86_400 - 60..=7 * 86_400).contains(&seconds), "{seconds}");

    app.get(format!("/invitations/{token}"))
        .await
        .assert_ok()
        .assert_inertia()
        .equals("invitation.email", "dev@example.com");

    Ok(())
}

#[laravel::test]
async fn a_new_invitation_replaces_the_pending_one(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Owner).await?;
    let old = invitation(&organization, "dev@example.com").await?;

    app.post("/members/invitations")
        .acting_as(&user)
        .form([("email", "dev@example.com"), ("role", "owner")])
        .await
        .assert_redirect();

    app.assert_model_missing(&old).await;
    let new = OrganizationInvitation::query().sole().await?;
    assert_eq!(new.role, Role::Owner);

    Ok(())
}

#[laravel::test]
async fn an_invitation_needs_a_valid_email_of_a_new_person(app: Application) -> laravel::Result<()> {
    let (user, _, organization) = workspace(Role::Admin).await?;
    let member = member_of(&organization, Role::Member).await?;

    app.post("/members/invitations")
        .acting_as(&user)
        .form([("email", "not-an-email"), ("role", "member")])
        .await
        .assert_invalid(&["email"]);
    app.post("/members/invitations")
        .acting_as(&user)
        .form([("email", "dev@example.com"), ("role", "boss")])
        .await
        .assert_invalid(&["role"]);
    app.post("/members/invitations")
        .acting_as(&user)
        .form([("email", member.email.to_uppercase().as_str()), ("role", "member")])
        .await
        .assert_invalid_messages(&[("email", "This person is already a member.")]);

    app.assert_database_count("organization_invitations", 0).await;

    Ok(())
}

#[laravel::test]
async fn an_admin_cannot_invite_an_owner(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Admin).await?;

    app.post("/members/invitations")
        .acting_as(&user)
        .form([("email", "boss@example.com"), ("role", "owner")])
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_invite(app: Application) -> laravel::Result<()> {
    let (user, _, _) = workspace(Role::Member).await?;

    app.post("/members/invitations")
        .acting_as(&user)
        .form([("email", "x@example.com"), ("role", "member")])
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn change_the_role_and_remove_a_member(app: Application) -> laravel::Result<()> {
    let (owner, project, organization) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;
    let assigned = issue(&project, &member).await?;
    let other = organization_with_project("Other").await?;
    create!(OrganizationUser {
        organization_id: other.0.id,
        user_id: member.id,
        role: Role::Member,
    })
    .await?;
    let elsewhere = issue(&other.1, &member).await?;

    app.patch(format!("/members/{}", member.id))
        .acting_as(&owner)
        .from("/members")
        .form([("role", "admin")])
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", format!("{} is now admin.", member.name));
    assert_eq!(role_of(&organization, &member).await?, Some(Role::Admin));

    app.delete(format!("/members/{}", member.id))
        .acting_as(&owner)
        .from("/members")
        .follow_redirects()
        .await
        .assert_inertia()
        .flash(
            "toast",
            json!({ "type": "success", "message": format!("{} was removed.", member.name) }),
        );
    assert_eq!(role_of(&organization, &member).await?, None);

    // The member keeps no assigned issue in this organization, and keeps the others.
    assert_eq!(Issue::find_or_fail(assigned.id).await?.assigned_user_id, None);
    assert_eq!(
        Issue::find_or_fail(elsewhere.id).await?.assigned_user_id,
        Some(member.id)
    );

    Ok(())
}

async fn organization_with_project(name: &str) -> laravel::Result<(Organization, Project)> {
    let organization = organization(name).await?;
    let project = create_project(&organization, "Web", None).await?;

    Ok((organization, project))
}

#[laravel::test]
async fn the_last_owner_stays(app: Application) -> laravel::Result<()> {
    let (owner, _, organization) = workspace(Role::Owner).await?;

    app.patch(format!("/members/{}", owner.id))
        .acting_as(&owner)
        .form([("role", "member")])
        .await
        .assert_invalid_messages(&[("role", LAST_OWNER)]);
    app.delete(format!("/members/{}", owner.id))
        .acting_as(&owner)
        .await
        .assert_invalid_messages(&[("role", LAST_OWNER)]);

    assert_eq!(role_of(&organization, &owner).await?, Some(Role::Owner));

    Ok(())
}

#[laravel::test]
async fn an_owner_can_make_a_member_an_owner(app: Application) -> laravel::Result<()> {
    let (owner, _, organization) = workspace(Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;

    app.patch(format!("/members/{}", member.id))
        .acting_as(&owner)
        .form([("role", "owner")])
        .await
        .assert_redirect()
        .assert_valid(&["role"]);

    assert_eq!(role_of(&organization, &member).await?, Some(Role::Owner));

    Ok(())
}

/// The SQL of each query that runs while `action` runs.
async fn queries<F: Future>(action: F) -> (F::Output, Vec<String>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&log);
    db::listen(move |query| sink.lock().unwrap().push(query.sql.to_lowercase().replace('`', "\"")));

    let output = action.await;
    let sql = log.lock().unwrap().clone();

    (output, sql)
}

fn position(queries: &[String], pattern: impl Fn(&str) -> bool) -> Option<usize> {
    queries.iter().position(|sql| pattern(sql))
}

/// Two owners who change each other at the same time must not leave the organization with no
/// owner. The check and the change run in one transaction that locks the organization row first.
fn assert_lock_before_change(queries: &[String], change: impl Fn(&str) -> bool) {
    let savepoint = position(queries, |sql| sql.starts_with("savepoint") || sql.starts_with("begin"));
    let lock = position(queries, |sql| {
        sql.starts_with("select") && sql.contains("from \"organizations\"") && sql.contains(" in ")
    });
    let update = position(queries, change);

    let (Some(savepoint), Some(lock), Some(update)) = (savepoint, lock, update) else {
        panic!("Missing transaction, lock or change in {queries:#?}");
    };
    assert!(savepoint < lock, "The lock is not in the transaction: {queries:#?}");
    assert!(lock < update, "The change runs before the lock: {queries:#?}");

    if std::env::var("TEST_DATABASE_URL").is_ok_and(|url| url.starts_with("postgres")) {
        assert!(queries[lock].contains("for update"), "No FOR UPDATE: {}", queries[lock]);
    }
}

#[laravel::test]
async fn an_owner_role_change_locks_the_organization_before_the_change(app: Application) -> laravel::Result<()> {
    let (owner, _, organization) = workspace(Role::Owner).await?;
    let second = member_of(&organization, Role::Owner).await?;

    let (response, sql) = queries(
        app.patch(format!("/members/{}", second.id))
            .acting_as(&owner)
            .form([("role", "member")])
            .into_future(),
    )
    .await;
    response.assert_redirect().assert_valid(&["role"]);

    assert_lock_before_change(&sql, |sql| sql.starts_with("update \"organization_user\" set"));
    assert_eq!(role_of(&organization, &second).await?, Some(Role::Member));

    Ok(())
}

#[laravel::test]
async fn an_owner_remove_locks_the_organization_before_the_change(app: Application) -> laravel::Result<()> {
    let (owner, _, organization) = workspace(Role::Owner).await?;
    let second = member_of(&organization, Role::Owner).await?;

    let (response, sql) = queries(
        app.delete(format!("/members/{}", second.id))
            .acting_as(&owner)
            .into_future(),
    )
    .await;
    response.assert_redirect().assert_valid(&["role"]);

    assert_lock_before_change(&sql, |sql| sql.starts_with("delete from \"organization_user\""));
    assert_eq!(role_of(&organization, &second).await?, None);

    Ok(())
}

#[laravel::test]
async fn an_admin_cannot_change_an_owner(app: Application) -> laravel::Result<()> {
    let (admin, _, organization) = workspace(Role::Admin).await?;
    let owner = member_of(&organization, Role::Owner).await?;
    let member = member_of(&organization, Role::Member).await?;

    app.patch(format!("/members/{}", owner.id))
        .acting_as(&admin)
        .form([("role", "member")])
        .await
        .assert_forbidden();
    app.delete(format!("/members/{}", owner.id))
        .acting_as(&admin)
        .await
        .assert_forbidden();
    app.patch(format!("/members/{}", member.id))
        .acting_as(&admin)
        .form([("role", "owner")])
        .await
        .assert_forbidden();

    assert_eq!(role_of(&organization, &owner).await?, Some(Role::Owner));
    assert_eq!(role_of(&organization, &member).await?, Some(Role::Member));

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_change_or_remove_members(app: Application) -> laravel::Result<()> {
    let (member, _, organization) = workspace(Role::Member).await?;
    let other = member_of(&organization, Role::Member).await?;

    app.patch(format!("/members/{}", other.id))
        .acting_as(&member)
        .form([("role", "admin")])
        .await
        .assert_forbidden();
    app.delete(format!("/members/{}", other.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn a_user_of_another_organization_answers_404(app: Application) -> laravel::Result<()> {
    let (owner, _, _) = workspace(Role::Owner).await?;
    let other = organization("Other").await?;
    let stranger = member_of(&other, Role::Member).await?;

    app.patch(format!("/members/{}", stranger.id))
        .acting_as(&owner)
        .form([("role", "admin")])
        .await
        .assert_not_found();
    app.delete(format!("/members/{}", stranger.id))
        .acting_as(&owner)
        .await
        .assert_not_found();
    app.delete("/members/999999999")
        .acting_as(&owner)
        .await
        .assert_not_found();

    assert_eq!(role_of(&other, &stranger).await?, Some(Role::Member));

    Ok(())
}

#[laravel::test]
async fn a_text_id_answers_404(app: Application) -> laravel::Result<()> {
    let (owner, _, _) = workspace(Role::Owner).await?;

    app.patch("/members/abc")
        .acting_as(&owner)
        .form([("role", "admin")])
        .await
        .assert_not_found();
    app.delete("/members/abc").acting_as(&owner).await.assert_not_found();
    app.delete("/members/invitations/abc")
        .acting_as(&owner)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_member_who_leaves_goes_home(app: Application) -> laravel::Result<()> {
    let (admin, _, organization) = workspace(Role::Admin).await?;
    member_of(&organization, Role::Owner).await?;

    app.delete(format!("/members/{}", admin.id))
        .acting_as(&admin)
        .from("/members")
        .await
        .assert_redirect_to("/");

    assert_eq!(role_of(&organization, &admin).await?, None);

    Ok(())
}

#[laravel::test]
async fn revoke_an_invitation(app: Application) -> laravel::Result<()> {
    let (owner, _, organization) = workspace(Role::Owner).await?;
    let mine = invitation(&organization, "new@example.com").await?;
    let foreign = invitation(&organization_with_project("Other").await?.0, "x@example.com").await?;

    app.delete(format!("/members/invitations/{}", foreign.id))
        .acting_as(&owner)
        .await
        .assert_not_found();
    app.delete(format!("/members/invitations/{}", mine.id))
        .acting_as(&owner)
        .from("/members")
        .follow_redirects()
        .await
        .assert_inertia()
        .flash("toast.message", "Invitation revoked. The link does not work now.");

    app.assert_model_missing(&mine).await;
    app.assert_model_exists(&foreign).await;

    Ok(())
}

#[laravel::test]
async fn a_member_cannot_revoke_an_invitation(app: Application) -> laravel::Result<()> {
    let (member, _, organization) = workspace(Role::Member).await?;
    let pending = invitation(&organization, "new@example.com").await?;

    app.delete(format!("/members/invitations/{}", pending.id))
        .acting_as(&member)
        .await
        .assert_forbidden();

    app.assert_model_exists(&pending).await;

    Ok(())
}

/// An invitation that `inviter` made.
async fn invitation_of(
    organization: &Organization,
    inviter: &User,
    email: &str,
    role: Role,
) -> laravel::Result<OrganizationInvitation> {
    create!(OrganizationInvitation {
        organization_id: organization.id,
        email,
        role,
        token_hash: OrganizationInvitation::hash_token(&OrganizationInvitation::new_token()),
        invited_by_user_id: Some(inviter.id),
        expires_at: laravel::now().plus(7.days()),
    })
    .await
}

/// A removed admin came back with an open invitation that they made for a second email.
#[laravel::test]
async fn a_removed_member_leaves_no_open_invitation(app: Application) -> laravel::Result<()> {
    let (owner, _, organization) = workspace(Role::Owner).await?;
    let admin = member_of(&organization, Role::Admin).await?;
    let other = organization_with_project("Other").await?.0;
    let open = invitation_of(&organization, &admin, "second@example.com", Role::Admin).await?;
    let mut used = invitation_of(&organization, &admin, "used@example.com", Role::Member).await?;
    update!(used {
        accepted_at: laravel::now()
    })
    .await?;
    let of_owner = invitation_of(&organization, &owner, "third@example.com", Role::Member).await?;
    let elsewhere = invitation_of(&other, &admin, "fourth@example.com", Role::Member).await?;

    app.delete(format!("/members/{}", admin.id))
        .acting_as(&owner)
        .await
        .assert_redirect();

    app.assert_model_missing(&open).await;
    app.assert_model_exists(&used).await;
    app.assert_model_exists(&of_owner).await;
    app.assert_model_exists(&elsewhere).await;

    Ok(())
}

/// The open invitations that the person cannot make with the new role end.
#[laravel::test]
async fn a_lower_role_ends_the_open_invitations_above_its_rights(app: Application) -> laravel::Result<()> {
    let (owner, _, organization) = workspace(Role::Owner).await?;
    let person = member_of(&organization, Role::Owner).await?;
    let for_owner = invitation_of(&organization, &person, "second@example.com", Role::Owner).await?;
    let for_admin = invitation_of(&organization, &person, "third@example.com", Role::Admin).await?;
    let for_member = invitation_of(&organization, &person, "fourth@example.com", Role::Member).await?;

    // An admin cannot invite an owner.
    app.patch(format!("/members/{}", person.id))
        .acting_as(&owner)
        .form([("role", "admin")])
        .await
        .assert_redirect();
    app.assert_model_missing(&for_owner).await;
    app.assert_model_exists(&for_admin).await;
    app.assert_model_exists(&for_member).await;

    // A member cannot invite.
    app.patch(format!("/members/{}", person.id))
        .acting_as(&owner)
        .form([("role", "member")])
        .await
        .assert_redirect();
    app.assert_model_missing(&for_admin).await;
    app.assert_model_missing(&for_member).await;

    Ok(())
}

#[laravel::test]
async fn a_deleted_account_leaves_no_open_invitation(app: Application) -> laravel::Result<()> {
    let (_, _, organization) = workspace(Role::Owner).await?;
    let admin = member_of(&organization, Role::Admin).await?;
    let open = invitation_of(&organization, &admin, "second@example.com", Role::Admin).await?;

    last_owner::delete_account(&admin).await?;

    app.assert_model_missing(&admin).await;
    app.assert_model_missing(&open).await;

    Ok(())
}
