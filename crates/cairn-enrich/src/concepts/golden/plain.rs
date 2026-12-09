// A trait, impl Shape for Circle, async, match, let, dyn, 'a and macro! in a comment.
/// Docs may say `x?` and `.await` and `|x| x` without being code.
struct Plain {
    n: i32,
}

fn text() -> String {
    "async fn match x? impl Trait for T where T: Clone <'a> |x| macro_rules! dyn".to_owned()
}

fn add(a: i32, b: i32) -> i32 {
    let c = a | b;
    if c > 1 || a < b { a } else { b }
}

fn chain(v: Vec<i32>) -> i32 {
    let matcher = 1;
    let dynamic = 2;
    let r#async = 3;
    matcher + dynamic + r#async + v.len() as i32
}
