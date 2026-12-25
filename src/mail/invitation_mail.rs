//! The plain-text email of an invitation to an organization. The MCP `invite-user` tool sends it.

use laravel::mail::{Mailable, Message};

use crate::models::OrganizationInvitation;
use crate::support::names;

pub struct InvitationMail {
    pub organization: String,
    pub url: String,
}

impl InvitationMail {
    /// The mail library refuses a subject with a line break, and an older name can have one.
    pub fn subject(&self) -> String {
        format!("Join {} on Mothtrap", names::clean(&self.organization))
    }

    /// The text body. The link works for `OrganizationInvitation::LIFETIME_DAYS` days.
    pub fn text(&self) -> String {
        format!(
            "You are invited to the organization {} on Mothtrap.\n\nOpen this link to join. It works for {} days:\n{}\n",
            self.organization,
            OrganizationInvitation::LIFETIME_DAYS,
            self.url
        )
    }
}

impl Mailable for InvitationMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(self.subject()).text(self.text()))
    }
}

#[cfg(test)]
mod tests {
    use super::InvitationMail;

    #[test]
    fn the_subject_is_one_line() {
        let mail = InvitationMail {
            organization: "Acme\r\nShop".to_owned(),
            url: "http://localhost/invitations/abc".to_owned(),
        };

        assert_eq!(mail.subject(), "Join Acme Shop on Mothtrap");
    }

    #[test]
    fn the_text_says_how_long_the_link_works() {
        let mail = InvitationMail {
            organization: "Acme".to_owned(),
            url: "http://localhost/invitations/abc".to_owned(),
        };

        assert_eq!(mail.subject(), "Join Acme on Mothtrap");
        assert_eq!(
            mail.text(),
            "You are invited to the organization Acme on Mothtrap.\n\nOpen this link to join. It works for 7 days:\nhttp://localhost/invitations/abc\n"
        );
    }
}
