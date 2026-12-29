//! The rows of the members page. Only an owner or an admin gets the emails and the open
//! invitations, so the caller says if the user can manage the members.

use std::collections::{HashMap, HashSet};

use laravel::prelude::*;
use serde::Serialize;

use crate::models::{OrganizationId, OrganizationInvitation, OrganizationUser, Project, Role, User, UserId};
use crate::services::project_access;
use crate::support::utc;

/// A member of the organization. A list of fields, not the model, so a new column never reaches
/// the page.
#[derive(Debug, Serialize)]
pub struct MemberRow {
    pub id: UserId,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    pub role: Role,
    pub joined_at: Option<String>,
}

/// An open invitation: not accepted, expired or not.
#[derive(Debug, Serialize)]
pub struct InvitationRow {
    pub id: i64,
    pub email: String,
    pub role: Role,
    pub expires_at: String,
    pub expired: bool,
    pub invited_by: Option<String>,
}

/// The members in name order. `with_emails` adds the email of each member.
pub async fn members(organization_id: OrganizationId, with_emails: bool) -> laravel::Result<Vec<MemberRow>> {
    let memberships: HashMap<UserId, OrganizationUser> = OrganizationUser::query()
        .filter(OrganizationUser::organization_id.eq(organization_id))
        .get()
        .await?
        .into_iter()
        .map(|membership| (membership.user_id, membership))
        .collect();

    if memberships.is_empty() {
        return Ok(Vec::new());
    }

    let users = User::query()
        .filter(User::id.is_in(memberships.keys().copied().collect::<Vec<_>>()))
        .order_by(User::name.asc())
        .order_by(User::id.asc())
        .get()
        .await?;

    Ok(users
        .into_iter()
        .filter_map(|user| {
            let membership = memberships.get(&user.id)?;

            Some(MemberRow {
                id: user.id,
                name: user.name,
                email: with_emails.then_some(user.email),
                role: membership.role,
                joined_at: membership.created_at.map(utc::iso),
            })
        })
        .collect())
}

/// The members who can open the project, in name order, with no email.
pub async fn of_project(project: &Project) -> laravel::Result<Vec<MemberRow>> {
    let can_open: HashSet<UserId> = User::query()
        .filter(project_access::can_open(project.id))
        .pluck(User::id)
        .await?
        .into_iter()
        .collect();
    let mut rows = members(project.organization_id, false).await?;
    rows.retain(|member| can_open.contains(&member.id));

    Ok(rows)
}

/// The open invitations, newest first.
pub async fn open_invitations(organization_id: OrganizationId) -> laravel::Result<Vec<InvitationRow>> {
    let invitations = OrganizationInvitation::query()
        .filter(
            OrganizationInvitation::organization_id.eq(organization_id) & OrganizationInvitation::accepted_at.is_null(),
        )
        .order_by(OrganizationInvitation::id.desc())
        .get()
        .await?;

    let inviter_ids: Vec<UserId> = invitations
        .iter()
        .filter_map(|invitation| invitation.invited_by_user_id)
        .collect();
    let inviters: HashMap<UserId, String> = if inviter_ids.is_empty() {
        HashMap::new()
    } else {
        User::query()
            .filter(User::id.is_in(inviter_ids))
            .get()
            .await?
            .into_iter()
            .map(|user| (user.id, user.name))
            .collect()
    };

    Ok(invitations
        .into_iter()
        .map(|invitation| InvitationRow {
            id: invitation.id,
            invited_by: invitation.invited_by_user_id.and_then(|id| inviters.get(&id).cloned()),
            email: invitation.email,
            role: invitation.role,
            expires_at: utc::iso(invitation.expires_at),
            expired: invitation.expires_at.is_past(),
        })
        .collect())
}
