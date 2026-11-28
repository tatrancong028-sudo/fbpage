#![forbid(unsafe_code)]

fn main() {
    if let Err(err) = fbpage::run() {
        eprintln!("fbpage: khong khoi dong: {err}");
        std::process::exit(1);
    }
}
