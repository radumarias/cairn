use std::fmt::Display;

trait Shape {
    fn area(&self) -> f64;
}

struct Circle(f64);

impl Shape for Circle {
    fn area(&self) -> f64 {
        3.14 * self.0 * self.0
    }
}

impl Circle {
    fn new(r: f64) -> Self {
        Circle(r)
    }
}

fn show<T: Display>(x: T) -> String {
    format!("{x}")
}

fn pick<T, U>(a: T, _b: U) -> T
where
    T: Clone,
{
    a
}

fn longest<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.len() > b.len() { a } else { b }
}

const NAME: &'static str = "cairn";

fn boxed() -> Box<dyn Shape> {
    Box::new(Circle::new(1.0))
}

fn make() -> impl Fn(i32) -> i32 {
    |x| x + 1
}

async fn fetch() -> u8 {
    1
}

async fn run() -> u8 {
    let a = fetch().await;
    let b = async { 2 }.await;
    a + b
}

macro_rules! twice {
    ($e:expr) => {
        $e + $e
    };
}

fn parse(s: &str) -> Result<i32, std::num::ParseIntError> {
    let n = s.trim().parse::<i32>()?;
    println!("{n}");
    Ok(twice!(n))
}

fn classify(v: Option<i32>) -> &'static str {
    match v {
        Some(0) => "zero",
        Some(_) => "some",
        None => "none",
    }
}

fn first(v: &[i32]) -> i32 {
    if let Some(x) = v.first() {
        return *x;
    }
    let mut it = v.iter();
    while let Some(x) = it.next() {
        return *x;
    }
    v.iter().map(|a| a * 2).sum()
}
