//! The code of the outside services that a project can link to: the GitHub code links, the GitHub
//! App (the JWT, the installation tokens, the REST calls and the webhook), and the Linear calls of
//! the tickets.

pub mod github;
pub mod linear;
