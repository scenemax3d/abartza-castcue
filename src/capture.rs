use crate::preview::{self, Feed, Placement};
use eframe::egui;
use std::{
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn ffmpeg() -> PathBuf {
    if let Some(x) = std::env::var_os("CASTCUE_FFMPEG") {
        return x.into();
    }
    let local = std::env::current_exe()
        .unwrap()
        .with_file_name("ffmpeg.exe");
    if local.exists() {
        return local;
    }
    let installed = PathBuf::from(
        "C:/Python39/Lib/site-packages/imageio_ffmpeg/binaries/ffmpeg-win-x86_64-v7.1.exe",
    );
    if installed.exists() {
        return installed;
    }
    "ffmpeg.exe".into()
}
pub(crate) fn command() -> Command {
    let mut c = Command::new(ffmpeg());
    c.creation_flags(0x08000000)
        .args(["-hide_banner", "-loglevel", "error", "-n"]);
    c
}
pub fn folder() -> PathBuf {
    dirs::video_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_default()
        .join("CastCue")
}
#[derive(Default)]
pub struct Devices {
    pub cams: Vec<String>,
    pub mics: Vec<String>,
}
fn parse(s: &str) -> Devices {
    let mut d = Devices::default();
    for line in s.lines() {
        if let Some((_, name)) = line.split_once('"')
            && let Some((name, kind)) = name.rsplit_once('"')
        {
            match kind.trim() {
                "(video)" => d.cams.push(name.into()),
                "(audio)" => d.mics.push(name.into()),
                _ => (),
            }
        }
    }
    d
}
pub fn devices() -> Result<Devices, String> {
    let out = command()
        .args([
            "-loglevel",
            "info",
            "-list_devices",
            "true",
            "-f",
            "dshow",
            "-i",
            "dummy",
        ])
        .output()
        .map_err(|_| "Couldn't find FFmpeg. Check CASTCUE_FFMPEG.".to_string())?;
    Ok(parse(&String::from_utf8_lossy(&out.stderr)))
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Area {
    pub fn screen() -> Self {
        unsafe {
            Self {
                x: 0,
                y: 0,
                w: GetSystemMetrics(SM_CXSCREEN) & !1,
                h: GetSystemMetrics(SM_CYSCREEN) & !1,
            }
        }
    }
    pub fn size(self) -> String {
        format!("{}x{}", self.w, self.h)
    }
    pub fn input(self, c: &mut Command) {
        self.desktop(c, "30");
    }
    pub fn desktop(self, c: &mut Command, fps: &str) {
        c.args([
            "-f",
            "gdigrab",
            "-probesize",
            "32",
            "-framerate",
            fps,
            "-offset_x",
            &self.x.to_string(),
            "-offset_y",
            &self.y.to_string(),
            "-video_size",
            &self.size(),
            "-i",
            "desktop",
        ]);
    }
}
pub fn snapshot() -> Result<egui::ColorImage, String> {
    let a = Area::screen();
    let mut c = command();
    a.input(&mut c);
    let bytes = c
        .args([
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .map_err(|e| e.to_string())?
        .stdout;
    if bytes.len() != (a.w * a.h * 3) as usize {
        return Err("Couldn't preview your screen. Check FFmpeg.".into());
    }
    Ok(egui::ColorImage::from_rgb(
        [a.w as usize, a.h as usize],
        &bytes,
    ))
}
fn encode(c: &mut Command, a: Area, cam: Option<Placement>, mic: bool, file: &Path) {
    if let Some(place) = cam {
        c.args([
            "-filter_complex",
            &preview::camera_filter(place.pixels(a)),
            "-map",
            "[out]",
        ]);
    } else {
        c.args(["-map", if mic { "1:v" } else { "0:v" }]);
    }
    if mic {
        c.args([
            "-map",
            "0:a",
            "-af",
            preview::METER,
            "-c:a",
            "aac",
            "-b:a",
            "160k",
        ]);
    }
    c.args([
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "20",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
        "-fps_mode",
        "cfr",
        "-r",
        "30",
        "-g",
        "60",
        "-progress",
        "pipe:2",
    ])
    .arg(file);
    if cam.is_some() {
        preview::camera_output(c, "0:v");
    }
}
pub enum Event {
    Started,
    Done(Result<PathBuf, String>),
}
pub struct Session {
    pub feed: Feed,
    pub events: mpsc::Receiver<Event>,
    stop: mpsc::Sender<()>,
}
impl Session {
    pub fn stop(&self) {
        let _ = self.stop.send(());
    }
    pub fn start(
        ctx: egui::Context,
        a: Area,
        cam: Option<String>,
        mic: Option<String>,
        placement: Placement,
    ) -> Self {
        let (tx, events) = mpsc::channel();
        let (stop, rx) = mpsc::channel();
        let feed = Feed::default();
        let output = feed.clone();
        thread::spawn(move || {
            let result = record(
                a,
                cam.map(|name| (name, placement)),
                mic,
                rx,
                &tx,
                &ctx,
                output,
            );
            let _ = tx.send(Event::Done(result));
            ctx.request_repaint();
        });
        Self { events, stop, feed }
    }
}
fn record_command(
    a: Area,
    cam: Option<&(String, Placement)>,
    mic: Option<&str>,
    file: &Path,
) -> Command {
    let mut c = command();
    // DirectShow can take seconds to initialize. Opening gdigrab first would
    // timestamp a desktop frame before that delay, freezing the start of the MP4.
    let mut inputs = vec![];
    if let Some((v, _)) = cam {
        inputs.push(format!("video={v}"))
    }
    if let Some(m) = mic {
        inputs.push(format!("audio={m}"))
    }
    if !inputs.is_empty() {
        c.args([
            "-thread_queue_size",
            "128",
            "-rtbufsize",
            "128M",
            "-f",
            "dshow",
            "-probesize",
            "1000000",
            "-analyzeduration",
            "200000",
            "-i",
            &inputs.join(":"),
        ]);
    }
    a.input(&mut c);
    encode(&mut c, a, cam.map(|c| c.1), mic.is_some(), file);
    c
}
fn record(
    a: Area,
    cam: Option<(String, Placement)>,
    mic: Option<String>,
    stop: mpsc::Receiver<()>,
    tx: &mpsc::Sender<Event>,
    ctx: &egui::Context,
    feed: Feed,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    let file = folder().join(
        chrono::Local::now()
            .format("CastCue %Y-%m-%d %H-%M-%S-%3f.mp4")
            .to_string(),
    );
    let mut c = record_command(a, cam.as_ref(), mic.as_deref(), &file);
    let mut child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Couldn't start FFmpeg. {e}"))?;
    let (first, progress) = mpsc::channel();
    let errors = feed.read(&mut child, Some(first));
    let start = Instant::now();
    let mut stopping = None;
    let mut started = false;
    loop {
        if progress.try_recv().is_ok() {
            started = true;
            let _ = tx.send(Event::Started);
            ctx.request_repaint();
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if status.success() && file.metadata().is_ok_and(|m| m.len() > 1500) {
                return Ok(file);
            }
            let msg = errors.join().unwrap_or_default();
            if cam.is_some() && preview::camera_busy(&msg) {
                return Err(
                    "Recording failed. Close any app using the camera, then try again.".into(),
                );
            }
            return Err(format!(
                "Recording failed. Check device access and free space. {}",
                msg.lines().next().unwrap_or("")
            ));
        }
        if stopping.is_none() && !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(b"q\n");
            }
            stopping = Some(Instant::now());
        }
        if (!started && start.elapsed().as_secs() > 20)
            || stopping.is_some_and(|t| t.elapsed().as_secs() > 10)
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err("FFmpeg stopped responding. Check your devices and try again.".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opens_devices_before_the_desktop_clock_starts() {
        let area = Area {
            x: 7,
            y: 117,
            w: 1906,
            h: 898,
        };
        let camera = ("Webcam".to_string(), Placement::default());
        for (cam, mic) in [
            (Some(&camera), None),
            (None, Some("Mic")),
            (Some(&camera), Some("Mic")),
        ] {
            let c = record_command(area, cam, mic, Path::new("clip.mp4"));
            let args: Vec<_> = c.get_args().collect();
            let index = |name: &str| args.iter().position(|v| *v == name).unwrap();
            assert!(index("dshow") < index("gdigrab"));
            assert_eq!(args[index("-fps_mode") + 1], "cfr");
            assert_eq!(args[index("-r") + 1], "30");
        }
    }
    #[test]
    fn recognizes_only_usable_sources() {
        let d = parse(
            r#"[dshow @ 1] "Webcam" (video)
[dshow @ 1] Alternative name "foo"
[dshow @ 1] "Logi Capture" (none)
[dshow @ 1] "Microphone (USB)" (audio)"#,
        );
        assert_eq!(d.cams, ["Webcam"]);
        assert_eq!(d.mics, ["Microphone (USB)"]);
    }
    #[test]
    #[ignore = "requires FFmpeg with lavfi and x264"]
    fn synthetic_inputs() {
        let area = Area {
            x: 0,
            y: 0,
            w: 640,
            h: 360,
        };
        for (cam, mic) in [(false, false), (true, false), (false, true), (true, true)] {
            let file = std::env::temp_dir().join(format!(
                "castcue-test-{}-{cam}-{mic}.mp4",
                std::process::id()
            ));
            let mut c = command();
            let mut sources = vec![];
            if cam {
                sources.push("color=red:s=320x240:r=30:d=1[out0]");
            }
            if mic {
                sources.push(if cam {
                    "sine=d=1[out1]"
                } else {
                    "sine=d=1[out0]"
                });
            }
            if !sources.is_empty() {
                c.args(["-f", "lavfi", "-i", &sources.join(";")]);
            }
            c.args(["-f", "lavfi", "-i", "color=c=blue:s=640x360:r=30:d=1"]);
            encode(
                &mut c,
                area,
                cam.then_some(Placement {
                    x: 0.5,
                    y: 0.5,
                    fraction: 0.5,
                }),
                mic,
                &file,
            );
            let out = c.output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(!out.stdout.is_empty(), cam);
            assert_eq!(
                String::from_utf8_lossy(&out.stderr)
                    .contains("lavfi.astats.Overall.Peak_level=-18"),
                mic
            );
            let mut decode = command();
            decode.arg("-i").arg(&file).args(["-map", "0:v"]);
            if mic {
                decode.args(["-map", "0:a"]);
            }
            assert!(decode.args(["-f", "null", "-"]).status().unwrap().success());
            if cam {
                // A centered half-width red camera should cover [160,480) × [90,270).
                let decoded = command()
                    .arg("-i")
                    .arg(&file)
                    .args([
                        "-frames:v",
                        "1",
                        "-pix_fmt",
                        "rgb24",
                        "-f",
                        "rawvideo",
                        "pipe:1",
                    ])
                    .output()
                    .unwrap();
                assert!(decoded.status.success());
                let red = |x: usize, y: usize| decoded.stdout[(y * 640 + x) * 3] > 180;
                for (x, y) in [(160, 90), (479, 269), (320, 180)] {
                    assert!(red(x, y));
                }
                for (x, y) in [(159, 100), (480, 150), (300, 89), (300, 270)] {
                    assert!(!red(x, y));
                }
            }
            std::fs::remove_file(file).unwrap();
        }
    }
}
