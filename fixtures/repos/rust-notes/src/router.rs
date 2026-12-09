use crate::error::NotesError;
use crate::handler::{create_note, show_note};
use crate::model::{Request, Response};
use crate::service::NoteService;
use crate::store::Store;

pub fn dispatch<S: Store>(svc: &mut NoteService<S>, req: &Request) -> Result<Response, NotesError> {
    match req.route.as_str() {
        "create" => create_note(svc, req),
        "show" => {
            let id = req
                .body
                .parse()
                .map_err(|_| NotesError::BadId(req.body.clone()))?;
            show_note(svc, id)
        }
        other => Err(NotesError::UnknownRoute(other.to_string())),
    }
}
