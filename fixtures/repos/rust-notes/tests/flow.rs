use notes_fixture::app::run;
use notes_fixture::model::Request;
use notes_fixture::validate::check_title;

#[test]
fn create_flow_reaches_the_store() {
    let resp = run(&Request::new("create", "Hello", "body"));
    assert_eq!(resp.status, 201);
    assert_eq!(resp.text, "created 1");
}

#[test]
fn empty_title_is_a_400() {
    let resp = run(&Request::new("create", "", "body"));
    assert_eq!(resp.status, 400);
}

#[test]
fn check_title_accepts_short_titles() {
    assert!(check_title("ok").is_ok());
}
