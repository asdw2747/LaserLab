#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    laserlab::util::install_startup_panic_hook();
    let project = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    if let Err(err) = laserlab::gui::run(project.as_deref()) {
        laserlab::util::report_startup_error("LaserLab could not start", &format!("{err:#}"));
        std::process::exit(1);
    }
}
