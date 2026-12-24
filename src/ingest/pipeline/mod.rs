//! The path of an event after the HTTP answer: the disk spool and the
//! worker that writes the spooled events to the database.

pub mod recent_ids;
pub mod spool;
pub mod worker;
