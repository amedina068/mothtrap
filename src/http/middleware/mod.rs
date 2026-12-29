mod api_token;
mod api_version;
mod appearance;
mod handle_inertia_requests;
mod history;
pub mod mcp;
mod password_checks;
mod password_confirmation;
mod proxy_trust;
pub mod security;
mod session_end;
mod setup;
mod trust_hosts;
mod web_headers;

pub use api_token::{
    UNAUTHENTICATED, authenticate_mcp_token, authenticate_token, ensure_product_ability, ensure_token_ability,
    throttle_token, unauthenticated,
};
pub use api_version::{VERSION_HEADER, add_version_header};
pub use appearance::share_appearance;
pub use handle_inertia_requests::HandleInertiaRequests;
pub use history::encrypt_history;
pub use password_checks::limit_password_checks;
pub use password_confirmation::require_password;
pub use proxy_trust::record_untrusted_forward;
pub use session_end::{SESSION_ENDED, flash_session_end};
pub use setup::redirect_to_setup;
pub use trust_hosts::{TrustHosts, UntrustedHost};
pub use web_headers::{FormActionOrigin, security_headers, track_signed_in_user};
