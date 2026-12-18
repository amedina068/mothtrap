//! The plain-text email to the old address after a change of the email address of an account.
//! A stolen session can change the email and then reset the password, so the old address must
//! know about the change.

use laravel::mail::{Mailable, Message};

pub struct EmailChangedMail {
    pub old_email: String,
    pub new_email: String,
}

impl EmailChangedMail {
    pub const SUBJECT: &str = "The email address of your rustybar account changed";

    /// The text body.
    pub fn text(&self) -> String {
        format!(
            "The email address of your rustybar account changed from {} to {}.\n\n\
             If you made this change, you do not need to do anything.\n\n\
             If you did not make this change, tell the owner of this rustybar instance at once. \
             The owner can make a new password link for your account with \"mothtrap user:password\".\n",
            self.old_email, self.new_email
        )
    }
}

impl Mailable for EmailChangedMail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(Self::SUBJECT).text(self.text()))
    }
}
