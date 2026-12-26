//! Prints the issue that sharing a view writes:
//!
//! `cargo run --example issue -p evolos-sharing --target x86_64-pc-windows-gnu -- FILE`

fn main() {
    let file = std::env::args().nth(1).expect("a file with a view");
    let text = std::fs::read_to_string(file).expect("the file");
    match evolos_sharing::Contribution::new(&text) {
        Ok(made) => println!("{}", String::from_utf8_lossy(&made.issue())),
        Err(problem) => eprintln!("Not sent: {problem:?}"),
    }
}
