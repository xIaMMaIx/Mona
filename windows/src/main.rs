#![windows_subsystem = "windows"]

fn main() {
    if let Err(e) = mona::app::run() { mona::system::alert(&format!("Mona could not start.\n\n{e}")) }
}
