use crate::model::{Request, Response};
use crate::router::dispatch;
use crate::service::NoteService;
use crate::store::MemoryStore;

/// Builds the service and handles one request, turning errors into a 400 response.
pub fn run(req: &Request) -> Response {
    let mut svc = NoteService::new(MemoryStore::new());
    match dispatch(&mut svc, req) {
        Ok(resp) => resp,
        Err(e) => Response {
            status: 400,
            text: e.to_string(),
        },
    }
}
