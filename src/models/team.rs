use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct Team {
    pub id: i64,
    pub organization_id: i64,
    pub name: String,
    pub slug: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

#[model(table = "team_user")]
pub struct TeamUser {
    pub id: i64,
    pub team_id: i64,
    pub user_id: i64,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}
