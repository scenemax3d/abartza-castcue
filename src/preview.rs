use crate::capture::{Area, command};
use eframe::egui::*;
use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

pub const METER: &str = r"aresample=async=1000,astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=Peak_level,ametadata=print:key=lavfi.astats.Overall.Peak_level:file='pipe\:2':direct=1";
const CROP: &str = "crop=w='min(iw,ih*16/9)':h='min(ih,iw*9/16)'";
pub fn camera_filter(rect: Area) -> String {
    format!(
        "[0:v]{CROP},scale={}:{},setsar=1[face];[1:v][face]overlay={}:{}[out]",
        rect.w, rect.h, rect.x, rect.y
    )
}
pub fn camera_output(c: &mut Command, stream: &str) {
    c.args([
        "-map",
        stream,
        "-vf",
        &format!("fps=15,{CROP},scale=320:180,setsar=1"),
        "-pix_fmt",
        "rgb24",
        "-threads",
        "1",
        "-f",
        "rawvideo",
        "-flush_packets",
        "1",
        "pipe:1",
    ]);
}

#[derive(Clone, Default)]
pub struct Feed {
    frame: Arc<Mutex<Option<Vec<u8>>>>,
    peak: Arc<Mutex<Option<(Instant, f32)>>>,
}
impl Feed {
    pub fn level(&self) -> Option<f32> {
        self.peak
            .lock()
            .unwrap()
            .map(|(t, db)| (db - t.elapsed().as_secs_f32() * 32.).max(-60.))
    }
    pub fn texture(&self, ctx: &Context, texture: &mut Option<TextureHandle>) {
        let frame = self.frame.lock().unwrap().take();
        if let Some(bytes) = frame {
            let image = ColorImage::from_rgb([320, 180], &bytes);
            if let Some(tex) = texture {
                tex.set(image, TextureOptions::LINEAR)
            } else {
                *texture = Some(ctx.load_texture("camera", image, TextureOptions::LINEAR));
            }
        }
    }
    pub fn read(
        &self,
        child: &mut Child,
        progress: Option<mpsc::Sender<u64>>,
    ) -> thread::JoinHandle<String> {
        if let Some(mut pipe) = child.stdout.take() {
            let frame = self.frame.clone();
            thread::spawn(move || {
                loop {
                    let mut bytes = vec![0; 320 * 180 * 3];
                    if pipe.read_exact(&mut bytes).is_err() {
                        break;
                    }
                    *frame.lock().unwrap() = Some(bytes);
                }
            });
        }
        let pipe = child.stderr.take().unwrap();
        let feed = self.clone();
        thread::spawn(move || {
            let mut errors = String::new();

            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if let Some(value) = line.strip_prefix("lavfi.astats.Overall.Peak_level=") {
                    if let Ok(db) = value.parse::<f32>() {
                        let level = feed.level().unwrap_or(-60.).max(db);
                        *feed.peak.lock().unwrap() = Some((Instant::now(), level));
                    }
                } else if let Some(value) = line.strip_prefix("frame=") {
                    if let Some(tx) = &progress
                        && let Ok(frames) = value.trim().parse::<u64>()
                        && frames > 0
                    {
                        let _ = tx.send(frames);
                    }
                } else if !line.starts_with("frame:") && !line.contains('=') && errors.len() < 8192
                {
                    errors.push_str(&line);
                    errors.push('\n');
                }
            }
            errors
        })
    }
}

pub fn camera_busy(message: &str) -> bool {
    message.contains("Could not run graph") || message.contains("device already in use")
}

#[derive(Default)]
pub struct Preview {
    name: Option<String>,
    child: Option<Child>,
    diagnostics: Option<thread::JoinHandle<String>>,
    retry_at: Option<Instant>,
    pub detail: String,
    pub feed: Feed,
    pub failed: bool,
}
impl Preview {
    pub fn reset(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.name = None;
        self.diagnostics = None;
        self.retry_at = None;
        self.detail.clear();
        self.failed = false;
        self.feed = Feed::default();
    }
    pub fn sync(&mut self, name: &Option<String>, camera: bool) -> bool {
        if *name == self.name {
            if let Some(c) = &mut self.child
                && !matches!(c.try_wait(), Ok(None))
            {
                self.child = None;
                self.failed = true;
                self.detail = self
                    .diagnostics
                    .take()
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                if camera && camera_busy(&self.detail) {
                    self.retry_at = Some(Instant::now() + Duration::from_secs(5));
                }
            }
            if self
                .retry_at
                .is_none_or(|deadline| Instant::now() < deadline)
            {
                return false;
            }
        }
        self.reset();
        if let Some(device) = name {
            self.name = name.clone();
            let mut c = command();
            let kind = if camera { "video" } else { "audio" };
            c.args([
                "-rtbufsize",
                "128M",
                "-f",
                "dshow",
                "-i",
                &format!("{kind}={device}"),
            ]);
            if camera {
                camera_output(&mut c, "0:v");
                c.stdout(Stdio::piped());
            } else {
                c.args(["-map", "0:a", "-af", METER, "-f", "null", "-"])
                    .stdout(Stdio::null());
            }
            self.launch(c);
        }
        true
    }
    fn launch(&mut self, mut c: Command) {
        match c.stdin(Stdio::null()).stderr(Stdio::piped()).spawn() {
            Ok(mut child) => {
                self.diagnostics = Some(self.feed.read(&mut child, None));
                self.child = Some(child);
            }
            Err(e) => {
                self.failed = true;
                self.detail = e.to_string();
            }
        }
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.reset()
    }
}

// Position is relative to the free space around the overlay, so corners
// stay anchored when a different screen region is selected.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub fraction: f32,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            x: 0.96,
            y: 0.94,
            fraction: 0.30,
        }
    }
}
impl Placement {
    pub fn pixels(self, a: Area) -> Area {
        let even = |v: f32| ((v / 2.).round() as i32) * 2;
        let w = even(self.fraction * (a.w as f32).min(a.h as f32 * 16. / 9.)).clamp(8, a.w);
        let h = even(w as f32 * 9. / 16.).clamp(4, a.h);
        Area {
            x: even(self.x * (a.w - w) as f32).clamp(0, a.w - w),
            y: even(self.y * (a.h - h) as f32).clamp(0, a.h - h),
            w,
            h,
        }
    }
    fn rect(self, canvas: Rect, a: Area) -> Rect {
        let b = self.pixels(a);
        let scale = canvas.size() / vec2(a.w as f32, a.h as f32);
        Rect::from_min_size(
            canvas.min + scale * vec2(b.x as f32, b.y as f32),
            scale * vec2(b.w as f32, b.h as f32),
        )
    }
}
#[derive(Default)]
pub struct Editor {
    pub placement: Placement,
    drag: Option<(Pos2, Rect, Option<usize>)>,
}
impl Editor {
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        canvas: Rect,
        a: Area,
        tex: Option<&TextureHandle>,
        editable: bool,
    ) {
        let mut rect = self.placement.rect(canvas, a);
        let corners = |r: Rect| {
            [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ]
        };
        let radius = (rect.height() * 0.28).clamp(2., 10.);
        if editable {
            let response = ui.interact(rect.expand(radius), Id::new("move-camera"), Sense::drag());
            let hit = |pt: Pos2| {
                corners(rect)
                    .iter()
                    .position(|c| c.distance(pt) <= radius * 1.3)
            };
            if response.drag_started()
                && let Some(start) = ui.input(|i| i.pointer.press_origin())
            {
                self.drag = Some((start, rect, hit(start)));
            }
            if response.hovered() || response.dragged() {
                let corner = self
                    .drag
                    .map(|d| d.2)
                    .unwrap_or_else(|| response.hover_pos().and_then(hit));
                ui.ctx().set_cursor_icon(match corner {
                    Some(0 | 2) => CursorIcon::ResizeNwSe,
                    Some(_) => CursorIcon::ResizeNeSw,
                    None => CursorIcon::Grab,
                });
            }
            if response.dragged()
                && let Some((origin, initial, corner)) = self.drag
                && let Some(pt) = response.interact_pointer_pos()
            {
                let delta = pt - origin;
                let mut min = initial.min + delta;
                let mut size = initial.size();
                let max_w = canvas.width().min(canvas.height() * 16. / 9.);
                if let Some(i) = corner {
                    let fixed = corners(initial)[(i + 2) % 4];
                    let dir = vec2(
                        if i == 0 || i == 3 { -1. } else { 1. },
                        if i < 2 { -1. } else { 1. },
                    );
                    let available = (if dir.x > 0. {
                        canvas.right()
                    } else {
                        canvas.left()
                    } - fixed.x)
                        .abs();
                    let height = (if dir.y > 0. {
                        canvas.bottom()
                    } else {
                        canvas.top()
                    } - fixed.y)
                        .abs();
                    let limit = available.min(height * 16. / 9.).min(max_w);
                    let axis = dir * vec2(1., 9. / 16.);
                    let width = (initial.width() + delta.dot(axis) / axis.length_sq())
                        .clamp((max_w * 0.12).min(limit), limit);
                    size = vec2(width, width * 9. / 16.);
                    min = fixed.min(fixed + dir * size);
                    self.placement.fraction = width / max_w;
                }
                let free = canvas.size() - size;
                let xy = (min - canvas.min) / free.max(Vec2::splat(0.001));
                self.placement.x = xy.x.clamp(0., 1.);
                self.placement.y = xy.y.clamp(0., 1.);
                rect = self.placement.rect(canvas, a);
            }
            if !response.dragged() {
                self.drag = None;
            }
        }
        let p = ui.painter();
        if let Some(tex) = tex {
            p.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        } else {
            p.rect_filled(rect, 3, crate::INK);
            if rect.width() > 75. {
                crate::center(p, rect, "Camera", 14., Color32::WHITE);
            }
        }
        p.rect_stroke(
            rect,
            2,
            Stroke::new(1.5_f32, Color32::WHITE),
            StrokeKind::Outside,
        );
        if editable {
            for pt in corners(rect) {
                p.circle(
                    pt,
                    radius * 0.55,
                    Color32::WHITE,
                    Stroke::new(1.5_f32, crate::VIOLET),
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_directshow_conflicts_only() {
        assert!(camera_busy(
            "[dshow @ 123] Could not run graph (sometimes caused by a device already in use by other application)"
        ));
        assert!(!camera_busy("Could not find video device with name Webcam"));
        assert!(!camera_busy("Access denied"));
    }
    #[test]
    fn placement_matches_recorded_pixels() {
        let canvas = Area {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let p = Placement {
            x: 688. / 1074.,
            y: 394. / 604.,
            fraction: 846. / 1920.,
        };
        assert_eq!(
            p.pixels(canvas),
            Area {
                x: 688,
                y: 394,
                w: 846,
                h: 476
            }
        );
    }
    #[test]
    fn overlay_stays_inside_crops() {
        for (w, h) in [(64, 64), (64, 1080), (1920, 64), (800, 602), (1920, 1080)] {
            for x in [0., 0.5, 1.] {
                for y in [0., 0.5, 1.] {
                    for fraction in [0.12, 0.3, 1.] {
                        let rect = Placement { x, y, fraction }.pixels(Area {
                            x: 150,
                            y: 220,
                            w,
                            h,
                        });
                        assert!(rect.x >= 0 && rect.y >= 0 && rect.w > 0 && rect.h > 0);
                        assert!(rect.x + rect.w <= w && rect.y + rect.h <= h);
                        assert!([rect.x, rect.y, rect.w, rect.h].iter().all(|v| v % 2 == 0));
                    }
                }
            }
        }
    }
}

/// Capture the same physical rectangle as the recorder. Wait for a pause in a
/// resize gesture before starting FFmpeg so it never spawns per pointer event.
#[derive(Default)]
pub struct Screen {
    area: Option<Area>,
    changed: Option<Instant>,
    process: Preview,
    pub texture: Option<TextureHandle>,
}
impl Screen {
    pub fn sync(&mut self, ctx: &Context, area: Option<Area>) {
        if area != self.area {
            self.process.reset();
            self.area = area;
            self.texture = None;
            self.changed = Some(Instant::now());
        }
        let Some(area) = area else { return };
        if let Some(time) = self.changed {
            if time.elapsed() < Duration::from_millis(150) {
                return;
            }
            self.changed = None;
            let mut c = command();
            area.desktop(&mut c, "10");
            c.args([
                "-vf",
                "scale=320:180:flags=bilinear",
                "-pix_fmt",
                "rgb24",
                "-threads",
                "1",
                "-f",
                "rawvideo",
                "-flush_packets",
                "1",
                "pipe:1",
            ])
            .stdout(Stdio::piped());
            self.process.launch(c);
        }
        if let Some(child) = self.process.child.as_mut()
            && !matches!(child.try_wait(), Ok(None))
        {
            self.process.reset();
            self.texture = None;
            self.process.failed = true;
        }
        self.process.feed.texture(ctx, &mut self.texture);
    }
    pub fn failed(&self) -> bool {
        self.process.failed
    }
}
