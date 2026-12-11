#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Admin,
    Member,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caller {
    pub user: i64,
    pub role: Role,
}

impl Caller {
    pub fn local() -> Self {
        Caller {
            user: 0,
            role: Role::Admin,
        }
    }
}
