use notes_fixture::app::handle_request;
use notes_fixture::model::Request;

fn main() {
    let req = Request::build("create", "First note", "hello");
    let resp = handle_request(&req);
    println!("{} {}", resp.status, resp.text);
}
