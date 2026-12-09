use notes_fixture::app::run;
use notes_fixture::model::Request;

fn main() {
    let req = Request::new("create", "First note", "hello");
    let resp = run(&req);
    println!("{} {}", resp.status, resp.text);
}
