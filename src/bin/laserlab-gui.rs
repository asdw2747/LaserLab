#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    let project = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    if let Err(err) = laserlab::gui::run(project.as_deref()) {
        let message = format!("{err:#}");
        if rfd::MessageDialog::new()
            .set_title("LaserLab")
            .set_description(&message)
            .set_level(rfd::MessageLevel::Error)
            .show()
            != rfd::MessageDialogResult::Ok
        {
            // The dialog was shown; nothing else to do.
        }
    }
}
