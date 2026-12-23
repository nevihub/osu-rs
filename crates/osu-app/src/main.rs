// A GUI exe: a double-click opens no console window. `console::init` brings terminal output back.
#![windows_subsystem = "windows"]

mod launch;

fn main() -> std::process::ExitCode {
    launch::start()
}
