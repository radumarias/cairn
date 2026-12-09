use notes_fixture::app::handle_request;
use notes_fixture::model::Request;
use notes_fixture::validate::check_title;

#[test]
fn create_flow_reaches_the_store() {
    let resp = handle_request(&Request::build("create", "Hello", "body"));
    assert_eq!(resp.status, 201);
    assert_eq!(resp.text, "created 1");
}

#[test]
fn empty_title_is_a_400() {
    let resp = handle_request(&Request::build("create", "", "body"));
    assert_eq!(resp.status, 400);
}

#[test]
fn check_title_accepts_short_titles() {
    assert!(check_title("ok").is_ok());
}

#[test]
fn show_route_rejects_a_bad_id() {
    let resp = handle_request(&Request::build("show", "", "abc"));
    assert_eq!(resp.status, 400);
    assert!(resp.text.contains("bad note id"));
}

#[test]
fn show_route_reports_missing_note() {
    let resp = handle_request(&Request::build("show", "", "7"));
    assert_eq!(resp.status, 400);
    assert_eq!(resp.text, "note 7 not found");
}
