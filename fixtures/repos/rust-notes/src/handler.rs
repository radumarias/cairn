use crate::error::NotesError;
use crate::model::{Request, Response};
use crate::service::NoteService;
use crate::store::Store;

pub fn create_note<S: Store>(
    svc: &mut NoteService<S>,
    req: &Request,
) -> Result<Response, NotesError> {
    let note = svc.create(&req.title, &req.body)?;
    Ok(Response {
        status: 201,
        text: format!("created {}", note.id),
    })
}

pub fn show_note<S: Store>(svc: &NoteService<S>, id: u64) -> Result<Response, NotesError> {
    let note = svc.fetch(id)?;
    Ok(Response {
        status: 200,
        text: note.title,
    })
}
