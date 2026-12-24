#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(all(windows, target_arch = "x86_64"))]
fn main() {
    wulu_control::run_window();
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn main() {
    eprintln!("The native task window requires Windows x64.");
    std::process::exit(2);
}
