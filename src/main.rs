use anyhow::Result;
use clap::{Parser, Subcommand};
use laserlab::build::{BuildOptions, build, build_diagnostic};
use laserlab::progress::Reporter;
use laserlab::project::{
    DiscMode, Project, VideoEncoderMode, write_demo_project, write_popup_diagnostic_project,
};
use laserlab::{gui, media, util};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Parser)]
#[command(
    name = "laserlab",
    display_name = "LaserLab",
    version = laserlab::version::CLI_VERSION,
    long_version = laserlab::version::CLI_VERSION,
    about
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Create a demo project with generated media.
    Init {
        #[arg(default_value = "samples/demo")]
        dir: PathBuf,
        /// Generate the two-audio/two-subtitle Pop-Up Menu diagnostic preset.
        #[arg(long)]
        popup_diagnostic: bool,
    },
    /// Encode and author a BDMV folder.
    Build {
        project: PathBuf,
        /// Keep the intermediate encodes and menu assets.
        #[arg(long)]
        keep_work: bool,
        /// Use faster/lower-quality encoder settings.
        #[arg(long)]
        fast: bool,
        /// Also write a UDF ISO next to the output folder.
        #[arg(long)]
        iso: bool,
        /// Build a diagnostic disc that starts the title directly, with no menu.
        #[arg(long)]
        no_menu: bool,
        /// Override the output folder from the project file.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Video encoder: auto, x264, nvenc, qsv, or vaapi.
        #[arg(long, value_parser = parse_encoder_mode)]
        encoder: Option<VideoEncoderMode>,
    },
    /// Print source and project information.
    Info { project: PathBuf },
    /// Check the authored BDMV with libbluray tools when available.
    Check { project: PathBuf },
    /// Build a multi-path playback diagnostic disc.
    Diagnostic {
        project: PathBuf,
        /// Output folder; defaults to out-diagnostic next to the project output.
        #[arg(long)]
        output: Option<PathBuf>,
        /// Keep intermediate menu assets.
        #[arg(long)]
        keep_work: bool,
        /// Also write a UDF ISO next to the diagnostic folder.
        #[arg(long)]
        iso: bool,
        /// Video encoder: auto, x264, nvenc, qsv, or vaapi.
        #[arg(long, value_parser = parse_encoder_mode)]
        encoder: Option<VideoEncoderMode>,
    },
    /// Open the desktop editor.
    Gui {
        /// Optional project file to open; omitted opens a blank studio state.
        project: Option<PathBuf>,
    },
}

#[derive(Debug)]
enum Invocation {
    Gui(Option<PathBuf>),
    Cli(Commands),
}

fn is_known_subcommand(value: &str) -> bool {
    matches!(
        value,
        "init" | "build" | "info" | "check" | "diagnostic" | "gui" | "help"
    )
}

fn parse_invocation_from<I, T>(args: I) -> std::result::Result<Invocation, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
    if args.len() <= 1 {
        return Ok(Invocation::Gui(None));
    }
    if args.len() == 2 {
        let first = &args[1];
        let is_subcommand = first.to_str().is_some_and(is_known_subcommand);
        let is_flag = first.to_string_lossy().starts_with('-');
        if !is_subcommand && !is_flag {
            return Ok(Invocation::Gui(Some(PathBuf::from(first))));
        }
    }
    let cli = Cli::try_parse_from(args)?;
    match cli.command {
        Some(Commands::Gui { project }) => Ok(Invocation::Gui(project)),
        Some(command) => Ok(Invocation::Cli(command)),
        None => Ok(Invocation::Gui(None)),
    }
}

fn main() {
    util::install_startup_panic_hook();
    let invocation = match parse_invocation_from(std::env::args_os()) {
        Ok(invocation) => invocation,
        Err(err) => err.exit(),
    };
    let is_gui = matches!(&invocation, Invocation::Gui(_));
    let result = match invocation {
        Invocation::Gui(project) => gui::run(project.as_deref()),
        Invocation::Cli(command) => run_command(command),
    };
    if let Err(err) = result {
        if is_gui {
            util::report_startup_error("LaserLab could not start", &format!("{err:#}"));
            std::process::exit(1);
        }
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn parse_encoder_mode(value: &str) -> Result<VideoEncoderMode, String> {
    value.parse()
}

fn run_command(command: Commands) -> Result<()> {
    match command {
        Commands::Init {
            dir,
            popup_diagnostic,
        } => init(&dir, popup_diagnostic),
        Commands::Build {
            project,
            keep_work,
            fast,
            iso,
            no_menu,
            output,
            encoder,
        } => {
            let mut project = Project::load(&project)?;
            if fast {
                project.encoding.fast = true;
            }
            if let Some(output) = output {
                project.output = output;
            }
            if let Some(encoder) = encoder {
                project.encoding.encoder = encoder;
            }
            build(
                &project,
                &BuildOptions {
                    keep_work,
                    iso,
                    no_menu,
                    reporter: Reporter::console(),
                    hardware_support: None,
                },
            )?;
            Ok(())
        }
        Commands::Info { project } => {
            let project = Project::load(&project)?;
            println!("project: {}", project.name);
            println!("output:  {}", project.output.display());
            println!("encoder: {}", project.encoding.encoder.as_str());
            let support = laserlab::encode::detect_hardware_support();
            let resolved = laserlab::encode::resolve_encoder(project.encoding.encoder, &support);
            println!("hardware encoders: {}", support.summary());
            if resolved.backend.is_hardware() {
                println!(
                    "resolved encoder: {} ({})",
                    resolved.backend.id(),
                    resolved.backend.display_name()
                );
            } else {
                println!("resolved encoder: x264 (software)");
            }
            if let Some(reason) = &resolved.fallback_reason {
                println!("  fallback: {reason}");
            }
            println!(
                "media:   {}, {}, template {}",
                project.resolution().as_str(),
                {
                    let fps = project.fps()?;
                    format!("{}/{} fps", fps.0, fps.1)
                },
                project.menu.template.as_str()
            );
            println!(
                "disc:    {}, smart bitrate {}",
                project.encoding.disc_size.label(),
                if project.encoding.smart_bitrate {
                    "on"
                } else {
                    "off (manual bitrate)"
                }
            );
            println!("mode:    {}", project.disc_mode.as_str());
            if let Some(series) = &project.series {
                println!(
                    "series:  {} ({} per page, episode submenus {})",
                    series.series_title,
                    series.episodes_per_page,
                    if series.episode_submenus { "on" } else { "off" }
                );
                let subtitle = series.season_disc_subtitle();
                if !subtitle.is_empty() {
                    println!("         {subtitle}");
                }
            }
            for (i, title) in project.titles.iter().enumerate() {
                let info = media::probe(&title.video)?;
                if project.disc_mode == DiscMode::Series {
                    let ordinal = laserlab::features::feature_ordinal(&project, i);
                    let prefix = if title.kind == laserlab::project::ClipKind::SpecialFeature {
                        "special feature".to_string()
                    } else {
                        format!("episode {}", ordinal + 1)
                    };
                    println!(
                        "{}: {}  ({}x{} at {}, {:.3}s, {} audio, {} subtitles)",
                        prefix,
                        if title.kind == laserlab::project::ClipKind::SpecialFeature {
                            title.name.clone()
                        } else {
                            format!(
                                "E{:02} · {}",
                                title.display_episode_number(ordinal),
                                title.display_episode_title(ordinal)
                            )
                        },
                        info.width,
                        info.height,
                        info.fps
                            .map(|(n, d)| format!("{:.3} fps", n as f64 / d as f64))
                            .unwrap_or_else(|| "unknown fps".to_string()),
                        info.duration,
                        title.audio.len(),
                        title.subtitles.len()
                    );
                } else if title.kind == laserlab::project::ClipKind::SpecialFeature {
                    println!(
                        "special feature: {}  ({}x{} at {}, {:.3}s, {} audio, {} subtitles)",
                        title.name,
                        info.width,
                        info.height,
                        info.fps
                            .map(|(n, d)| format!("{:.3} fps", n as f64 / d as f64))
                            .unwrap_or_else(|| "unknown fps".to_string()),
                        info.duration,
                        title.audio.len(),
                        title.subtitles.len()
                    );
                } else {
                    let ordinal = laserlab::features::feature_ordinal(&project, i);
                    println!(
                        "title {}: {}  ({}x{} at {}, {:.3}s, {} audio, {} subtitles)",
                        ordinal + 1,
                        title.name,
                        info.width,
                        info.height,
                        info.fps
                            .map(|(n, d)| format!("{:.3} fps", n as f64 / d as f64))
                            .unwrap_or_else(|| "unknown fps".to_string()),
                        info.duration,
                        title.audio.len(),
                        title.subtitles.len()
                    );
                }
                println!("  video:    {}", title.video.display());
                println!("  chapters: {:?}", title.chapters);
                if let Some(synopsis) = title.synopsis.as_deref().filter(|s| !s.trim().is_empty()) {
                    println!("  synopsis: {synopsis}");
                }
            }
            Ok(())
        }
        Commands::Check { project } => {
            let project = Project::load(&project)?;
            check(&project)
        }
        Commands::Diagnostic {
            project,
            output,
            keep_work,
            iso,
            encoder,
        } => {
            let mut project = Project::load(&project)?;
            if let Some(encoder) = encoder {
                project.encoding.encoder = encoder;
            }
            project.output = output.unwrap_or_else(|| {
                project.output.with_file_name(format!(
                    "{}-diagnostic",
                    project
                        .output
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("out")
                ))
            });
            build_diagnostic(
                &project,
                &BuildOptions {
                    keep_work,
                    iso,
                    no_menu: false,
                    reporter: Reporter::console(),
                    hardware_support: None,
                },
            )?;
            Ok(())
        }
        Commands::Gui { project } => gui::run(project.as_deref()),
    }
}

fn check(project: &Project) -> Result<()> {
    let bdmv = project.output.join("BDMV");
    if !bdmv.join("index.bdmv").exists() {
        anyhow::bail!(
            "{} does not contain an authored BDMV folder",
            project.output.display()
        );
    }
    println!("BDMV: {}", bdmv.display());
    let bd_info = util::find_tool("bd_info");
    if let Some(tool) = bd_info {
        println!("\nlibbluray (bd_info):");
        let mut cmd = Command::new(tool);
        cmd.arg(&project.output);
        util::run_status(&mut cmd, "bd_info")?;
    } else {
        println!("bd_info not found; install libbluray-tools to check the disc.");
    }
    if let Some(tool) = util::find_tool("hdmv-menus") {
        println!("\nHDMV menus:");
        let mut cmd = Command::new(tool);
        cmd.arg(&project.output);
        util::run_status(&mut cmd, "hdmv-menus")?;
    }
    Ok(())
}

fn init(dir: &Path, popup_diagnostic: bool) -> Result<()> {
    let tools = util::check_tools();
    if !tools.ok() {
        anyhow::bail!("{}", tools.issues.join("\n"));
    }
    std::fs::create_dir_all(dir)?;
    let project_path = if popup_diagnostic {
        write_popup_diagnostic_project(dir)?
    } else {
        write_demo_project(dir)?
    };
    println!("Project: {}", project_path.display());

    let video = dir.join("feature.mp4");
    if !video.exists() {
        println!("Generating demo video...");
        let mut cmd = Command::new(util::ffmpeg());
        cmd.args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1280x720:rate=24000/1001:duration=12",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=12",
        ]);
        if popup_diagnostic {
            cmd.args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=660:sample_rate=48000:duration=12",
            ]);
        }
        cmd.args(["-map", "0:v:0", "-map", "1:a:0"]);
        if popup_diagnostic {
            cmd.args(["-map", "2:a:0"]);
        }
        cmd.args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "28",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ])
        .arg(&video);
        util::run(&mut cmd, "ffmpeg demo video")?;
    }
    if popup_diagnostic {
        for (name, text) in [
            (
                "subs-en.srt",
                "1\n00:00:01,000 --> 00:00:03,500\nEnglish subtitle track 1\n\n2\n00:00:06,000 --> 00:00:09,000\nEnglish subtitle track 2\n",
            ),
            (
                "subs-es.srt",
                "1\n00:00:01,000 --> 00:00:03,500\nPista de subtítulos en español 1\n\n2\n00:00:06,000 --> 00:00:09,000\nPista de subtítulos en español 2\n",
            ),
        ] {
            let path = dir.join(name);
            if !path.exists() {
                std::fs::write(path, text)?;
            }
        }
    }

    let background = dir.join("background.png");
    if !background.exists() {
        println!("Generating demo background...");
        let mut cmd = Command::new(util::ffmpeg());
        cmd.args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x102040:size=1920x1080:duration=1",
            "-frames:v",
            "1",
        ])
        .arg(&background);
        util::run(&mut cmd, "ffmpeg demo background")?;
    }

    let music = dir.join("music.ac3");
    if !music.exists() {
        println!("Generating demo music...");
        let mut cmd = Command::new(util::ffmpeg());
        cmd.args([
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:sample_rate=48000:duration=8",
            "-c:a",
            "ac3",
            "-b:a",
            "192k",
        ])
        .arg(&music);
        util::run(&mut cmd, "ffmpeg demo music")?;
    }

    println!("Build with:");
    println!("  cargo run -- build {}", project_path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> std::result::Result<Invocation, clap::Error> {
        parse_invocation_from(args.iter().copied())
    }

    #[test]
    fn zero_args_defaults_to_gui_without_demo_project() {
        match parse(&["laserlab"]).unwrap() {
            Invocation::Gui(project) => assert!(project.is_none()),
            other => panic!("unexpected invocation: {other:?}"),
        }
    }

    #[test]
    fn direct_toml_path_opens_gui() {
        match parse(&["laserlab", "foo.toml"]).unwrap() {
            Invocation::Gui(project) => assert_eq!(project.as_deref(), Some(Path::new("foo.toml"))),
            other => panic!("unexpected invocation: {other:?}"),
        }
    }

    #[test]
    fn gui_subcommand_accepts_optional_project() {
        match parse(&["laserlab", "gui"]).unwrap() {
            Invocation::Gui(project) => assert!(project.is_none()),
            other => panic!("unexpected invocation: {other:?}"),
        }
        match parse(&["laserlab", "gui", "project.toml"]).unwrap() {
            Invocation::Gui(project) => {
                assert_eq!(project.as_deref(), Some(Path::new("project.toml")))
            }
            other => panic!("unexpected invocation: {other:?}"),
        }
    }

    #[test]
    fn init_accepts_popup_diagnostic_preset() {
        match parse(&["laserlab", "init", "--popup-diagnostic", "popup-test"]).unwrap() {
            Invocation::Cli(Commands::Init {
                dir,
                popup_diagnostic,
            }) => {
                assert_eq!(dir, PathBuf::from("popup-test"));
                assert!(popup_diagnostic);
            }
            other => panic!("unexpected invocation: {other:?}"),
        }
    }

    #[test]
    fn existing_build_subcommand_still_parses_flags() {
        match parse(&["laserlab", "build", "project.toml", "--iso"]).unwrap() {
            Invocation::Cli(Commands::Build {
                project,
                iso,
                fast,
                no_menu,
                keep_work,
                output,
                encoder,
            }) => {
                assert_eq!(project, PathBuf::from("project.toml"));
                assert!(iso);
                assert!(!fast);
                assert!(!no_menu);
                assert!(!keep_work);
                assert!(output.is_none());
                assert!(encoder.is_none());
            }
            other => panic!("unexpected invocation: {other:?}"),
        }
    }
}
