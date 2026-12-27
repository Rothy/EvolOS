//! Prints the issue that sharing a view writes:
//!
//! `cargo run --example issue -p evolos-sharing --target x86_64-pc-windows-gnu -- FILE`

fn main() {
    let file = std::env::args().nth(1).expect("a file with a view");
    let text = std::fs::read_to_string(file).expect("the file");
    // Like the chat, which sends the parts one by one.
    let text = match evolos_view_parts::Parts::read(&text) {
        Ok(parts) if !text.starts_with('{') => {
            evolos_view_parts::together(&evolos_view_parts::list(&parts)).write()
        }
        _ => text,
    };
    match evolos_sharing::Contribution::new(&text) {
        Ok(made) => println!("{}", String::from_utf8_lossy(&made.issue())),
        Err(problem) => eprintln!("Not sent: {problem:?}"),
    }
}
