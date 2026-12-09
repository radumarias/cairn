#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub route: String,
    pub title: String,
    pub body: String,
}

impl Request {
    pub fn build(route: &str, title: &str, body: &str) -> Self {
        Request {
            route: route.to_string(),
            title: title.to_string(),
            body: body.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub text: String,
}
