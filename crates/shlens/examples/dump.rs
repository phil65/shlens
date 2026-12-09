fn main() {
    let src = std::env::args().nth(1).unwrap();
    if std::env::var("TREE").is_ok() {
        print!("{}", shlens::dump_tree(&src));
    }
    let flow = shlens::parse(&src);
    print!("{}", flow.render());
    println!("summary: {}", flow.summary());
    println!("files: {:?}", flow.files());
}
