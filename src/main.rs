#![windows_subsystem = "windows"]
mod border;
mod capture;
mod controls;
mod echo;
mod mixer;
mod preview;
mod settings;
mod sound;
use capture::{Area as Region, Devices, Event, Session, folder};
use eframe::egui::*;
use std::{path::PathBuf, sync::mpsc, thread, time::Duration};
const INK: Color32 = Color32::from_rgb(38, 34, 70);
const MUTED: Color32 = Color32::from_rgb(103, 99, 130);
const VIOLET: Color32 = Color32::from_rgb(94, 65, 210);
const BG: Color32 = Color32::from_rgb(247, 246, 253);
const LILAC: Color32 = Color32::from_rgb(232, 226, 255);
const WHITE: Color32 = Color32::WHITE;
fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn label(p: &Painter, x: f32, y: f32, s: impl ToString, size: f32, color: Color32) {
    p.text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        s,
        FontId::proportional(size),
        color,
    );
}
fn center(p: &Painter, rect: Rect, s: &str, size: f32, color: Color32) {
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        s,
        FontId::proportional(size),
        color,
    );
}
fn button(ui: &mut Ui, rect: Rect, s: &str, bg: Color32, fg: Color32) -> bool {
    let a = ui
        .interact(rect, ui.id().with(s), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(
        rect,
        12,
        if a.hovered() {
            bg.gamma_multiply(0.91)
        } else {
            bg
        },
    );
    center(
        ui.painter(),
        rect,
        s,
        if rect.height() > 50. { 19. } else { 15. },
        fg,
    );
    a.clicked()
}
fn landscape(p: &Painter, area: Region, camera: bool) {
    let frame = r(40., 105., 400., 225.);
    p.rect_filled(frame, 16, Color32::from_rgb(196, 222, 255));
    let sun = pos2(321., 182.);
    p.circle_filled(sun, 39., Color32::from_rgb(255, 210, 96));
    for x in [-12., 12.] {
        p.circle_filled(sun + vec2(x, -1.), 3., INK);
    }
    p.add(Shape::line(
        (-7..=7)
            .map(|i| sun + vec2(i as f32, 12. - (i * i) as f32 * 0.09))
            .collect(),
        Stroke::new(2.3_f32, INK),
    ));
    for (x, y) in [(113., 178.), (202., 149.), (390., 209.)] {
        p.rect_filled(r(x - 28., y, 56., 13.), 7, WHITE);
        p.circle_filled(pos2(x - 8., y), 13., WHITE);
        p.circle_filled(pos2(x + 8., y), 9., WHITE);
    }
    for (k, color) in [
        Color32::from_rgb(164, 160, 245),
        Color32::from_rgb(117, 102, 221),
        Color32::from_rgb(79, 61, 174),
    ]
    .into_iter()
    .enumerate()
    {
        let mut mesh = Mesh::default();
        for i in 0..=200 {
            let t = i as f32 / 200.;
            let x = 40. + 400. * t;
            let y = 241. + k as f32 * 26. + (t * 5.5 + k as f32 * 2.7).cos() * 22.;
            let d = (16. - (x - 40.).min(440. - x)).max(0.);
            mesh.colored_vertex(pos2(x, y), color);
            mesh.colored_vertex(pos2(x, 314. + (256. - d * d).sqrt()), color);
            if i > 0 {
                let j = i * 2;
                mesh.add_triangle(j - 2, j - 1, j);
                mesh.add_triangle(j, j - 1, j + 1);
            }
        }
        p.add(mesh);
    }
    if camera {
        return;
    }
    let tag = r(54., 119., 114., 28.);
    p.rect_filled(tag, 9, INK);
    center(p, tag, &area.size().replace('x', " × "), 14., WHITE);
}
fn device(ui: &mut Ui, y: f32, name: &str, items: &[String], choice: &mut Option<String>) {
    let p = ui.painter();
    let c = pos2(491., y);
    p.circle_filled(c, 17., LILAC);
    if name == "Camera" {
        p.rect_filled(
            Rect::from_center_size(c - vec2(2., 0.), vec2(13., 11.)),
            3,
            VIOLET,
        );
        p.add(Shape::convex_polygon(
            vec![c + vec2(4., 0.), c + vec2(10., -5.), c + vec2(10., 5.)],
            VIOLET,
            Stroke::NONE,
        ));
    } else {
        p.rect_filled(
            Rect::from_center_size(c - vec2(0., 3.), vec2(8., 13.)),
            4,
            VIOLET,
        );
        p.add(Shape::line(
            (0..=16)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::PI / 16.;
                    c + vec2(a.cos(), a.sin()) * 7.
                })
                .collect(),
            Stroke::new(1.7_f32, VIOLET),
        ));
        p.line_segment(
            [c + vec2(0., 7.), c + vec2(0., 11.)],
            Stroke::new(2.0_f32, VIOLET),
        );
    }
    label(p, 518., y, name, 18., INK);
    ui.scope_builder(
        UiBuilder::new().max_rect(r(482., y + 27., 282., 46.)),
        |ui| {
            ui.spacing_mut().interact_size.y = 41.;
            ui.spacing_mut().button_padding.x = 12.;
            ui.style_mut().override_text_style = Some(TextStyle::Body);
            ComboBox::from_id_salt(name)
                .width(282.)
                .truncate()
                .selected_text(choice.as_deref().unwrap_or("Off"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(choice, None, "Off");
                    for item in items {
                        ui.selectable_value(choice, Some(item.clone()), item);
                    }
                })
                .response
                .on_hover_text(choice.as_deref().unwrap_or("Off"));
        },
    );
}
#[derive(Default)]
struct App {
    check: Option<mixer::Check>,
    gains: mixer::Gains,
    prefs: settings::Store,
    computer_sound: bool,
    excluded: bool,
    border: Option<border::Border>,
    desktop: preview::Screen,
    camera: preview::Preview,
    microphone: preview::Preview,
    editor: preview::Editor,
    texture: Option<TextureHandle>,
    placing: Option<preview::Placement>,
    devices: Devices,
    cam: Option<String>,
    mic: Option<String>,
    area: Option<Region>,
    scan: Option<mpsc::Receiver<Result<Devices, String>>>,
    shot: Option<mpsc::Receiver<Result<ColorImage, String>>>,
    image: Option<TextureHandle>,
    anchor: Option<Pos2>,
    session: Option<Session>,
    elapsed: Option<u64>,
    paused: bool,
    restore_area: Option<Region>,
    saving: bool,
    closing: bool,
    controls: controls::Controls,
    error: String,
    last: Option<PathBuf>,
}
impl App {
    fn toggle(&mut self, ctx: &Context, stop_only: bool) {
        if self.saving {
            return;
        }
        if let Some(session) = &self.session {
            self.saving = true;
            session.stop();
        } else if self.controls.active() {
            self.controls.cancel();
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        } else if !stop_only && self.image.is_none() && self.shot.is_none() {
            if let Some(frame) = &self.border {
                self.area = Some(frame.sync(false));
            }
            let area = self.area.unwrap_or_else(Region::screen);
            self.check = None;
            self.error.clear();
            self.last = None;
            self.border = None;
            self.desktop.sync(ctx, None);
            self.camera.reset();
            self.microphone.reset();
            self.texture = None;
            if self.controls.begin(area) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            } else {
                self.error = "Could not show the countdown. Recording did not start.".into();
            }
        }
    }
    fn pause(&self) {
        if let Some(session) = &self.session
            && !self.saving
        {
            session.toggle_pause();
        }
    }
    fn maximize(&mut self) {
        if self.session.is_some() || self.controls.active() {
            return;
        }
        if let Some(frame) = &self.border {
            let current = frame.sync(false);
            let screen = Region::screen();
            let next = if current == screen {
                self.restore_area.take().unwrap_or(Region {
                    x: screen.w / 8,
                    y: screen.h / 8,
                    w: (screen.w * 3 / 4) & !1,
                    h: (screen.h * 3 / 4) & !1,
                })
            } else {
                self.restore_area = Some(current);
                screen
            };
            frame.set_area(next);
            self.area = Some(next);
        }
    }
    fn handle_controls(&mut self, ctx: &Context) {
        if let Some(action) = controls::take() {
            match action {
                controls::Action::Pause => self.pause(),
                controls::Action::Maximize => self.maximize(),
                controls::Action::Toggle => self.toggle(ctx, false),
                controls::Action::Stop => self.toggle(ctx, true),
            }
        }
        if self.controls.active() && ctx.input(|i| i.viewport().close_requested()) {
            self.controls.cancel();
            return;
        }
        if self.controls.ready() {
            let area = self.area.unwrap_or_else(Region::screen);
            self.border = border::Border::new(area, true).filter(|frame| frame.excluded);
            self.session = Some(Session::start(
                ctx.clone(),
                area,
                self.cam.clone(),
                self.mic.clone(),
                self.editor.placement,
                self.computer_sound,
                self.gains,
            ));
            if self.border.is_none() && !self.controls.hot {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            }
        }
    }

    fn place(&mut self, ctx: &Context, area: Region) {
        CentralPanel::default()
            .frame(Frame::NONE.fill(INK))
            .show(ctx, |ui| {
                let bounds = ui.max_rect();
                let screen = Region::screen();
                let scale = bounds.size() / vec2(screen.w as f32, screen.h as f32);
                let canvas = Rect::from_min_size(
                    bounds.min + vec2(area.x as f32, area.y as f32) * scale,
                    vec2(area.w as f32, area.h as f32) * scale,
                );
                let uv = Rect::from_min_max(
                    (canvas.min.to_vec2() / bounds.size()).to_pos2(),
                    (canvas.max.to_vec2() / bounds.size()).to_pos2(),
                );
                ui.painter()
                    .image(self.image.as_ref().unwrap().id(), canvas, uv, WHITE);
                self.editor
                    .draw(ui, canvas, area, self.texture.as_ref(), true);
                let middle = bounds.center().x;
                let y = if self.editor.placement.y > 0.5 {
                    18.
                } else {
                    bounds.bottom() - 74.
                };
                let bar = r(middle - 285., y, 570., 56.);
                ui.painter().rect_filled(bar, 16, INK);
                label(
                    ui.painter(),
                    bar.left() + 15.,
                    y + 28.,
                    "Drag to move  •  Pull a corner to resize",
                    15.,
                    WHITE,
                );
                let cancel = ctx.input(|i| i.key_pressed(Key::Escape))
                    || button(
                        ui,
                        r(middle + 13., y + 8., 122., 40.),
                        "Cancel",
                        LILAC,
                        VIOLET,
                    );
                let done = ctx.input(|i| i.key_pressed(Key::Enter))
                    || button(
                        ui,
                        r(middle + 145., y + 8., 130., 40.),
                        "Done",
                        VIOLET,
                        WHITE,
                    );
                if cancel || done {
                    if cancel {
                        self.editor.placement = self.placing.unwrap();
                    }
                    self.placing = None;
                    self.image = None;
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                }
            });
    }
    fn draw_preview(&mut self, ui: &mut Ui, area: Region, busy: bool, live: bool) {
        let p = ui.painter().clone();
        if self.paused {
            let frame = r(40., 105., 400., 225.);
            p.rect_filled(frame, 12, INK);
            center(&p, frame, "Recording paused", 21., WHITE);
            return;
        }
        if self.area.is_none() {
            landscape(&p, area, self.cam.is_some());
        }
        if self.cam.is_some() || self.area.is_some() {
            let frame = r(40., 105., 400., 225.);
            let size = vec2(area.w as f32, area.h as f32);
            let canvas =
                Rect::from_center_size(frame.center(), size * (400. / size.x).min(225. / size.y));
            if self.area.is_some() {
                p.rect_filled(frame, 12, INK);
                if let Some(tex) = &self.desktop.texture {
                    p.image(tex.id(), canvas, r(0., 0., 1., 1.), WHITE);
                } else {
                    let hint = if !live {
                        "Capture exclusion unavailable"
                    } else if self.desktop.failed() {
                        "Preview unavailable"
                    } else {
                        "Updating preview..."
                    };
                    center(&p, frame, hint, 15., WHITE);
                }
            }
            if self.cam.is_some() {
                self.editor
                    .draw(ui, canvas, area, self.texture.as_ref(), !busy);
            }
        }
    }
    fn meter(&self, p: &Painter) {
        let level = if let Some(s) = &self.session {
            s.feed.level()
        } else {
            self.microphone.feed.level()
        };
        let level = level
            .filter(|db| *db > -60.)
            .map(|db| db + self.gains.microphone as f32);
        if self.microphone.failed {
            label(p, 634., 125., "Mic unavailable", 14., Color32::DARK_RED);
            return;
        }
        for i in 0..18 {
            let col = if level.is_none_or(|db| db <= -60. + i as f32 * 3.33) {
                LILAC
            } else if i >= 17 {
                Color32::from_rgb(235, 69, 87)
            } else if i >= 15 {
                Color32::from_rgb(245, 173, 49)
            } else {
                Color32::from_rgb(35, 178, 140)
            };
            p.rect_filled(r(634. + i as f32 * 7., 118., 5., 15.), 2, col);
        }
    }
    fn refresh(&mut self, ctx: &Context) {
        let (tx, rx) = mpsc::channel();
        self.scan = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(capture::devices());
            ctx.request_repaint();
        });
    }
    fn pick(&mut self, ctx: &Context) {
        self.border = None;
        self.desktop.sync(ctx, None);
        let (tx, rx) = mpsc::channel();
        self.shot = Some(rx);
        let ctx = ctx.clone();
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(450));
            let _ = tx.send(capture::snapshot());
            ctx.request_repaint();
        });
    }
    fn select(&mut self, ctx: &Context) {
        ctx.set_cursor_icon(CursorIcon::Crosshair);
        let p = ctx.layer_painter(LayerId::background());
        let bounds = ctx.screen_rect();
        p.image(
            self.image.as_ref().unwrap().id(),
            bounds,
            r(0., 0., 1., 1.),
            WHITE,
        );
        let (down, up, pos, esc) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.key_pressed(Key::Escape) || i.pointer.secondary_clicked(),
            )
        });
        if down {
            self.anchor = pos;
        }
        let mut finish = esc;
        if let (Some(a), Some(b)) = (self.anchor, pos) {
            let rect = Rect::from_two_pos(a, b).intersect(bounds);
            let s = Region::screen();
            let scale = vec2(s.w as f32 / bounds.width(), s.h as f32 / bounds.height());
            let area = Region {
                x: (rect.left() * scale.x) as i32,
                y: (rect.top() * scale.y) as i32,
                w: (rect.width() * scale.x) as i32 & !1,
                h: (rect.height() * scale.y) as i32 & !1,
            };
            for region in [
                Rect::from_min_max(bounds.min, pos2(bounds.right(), rect.top())),
                Rect::from_min_max(pos2(0., rect.bottom()), bounds.max),
                r(0., rect.top(), rect.left(), rect.height()),
                r(
                    rect.right(),
                    rect.top(),
                    bounds.right() - rect.right(),
                    rect.height(),
                ),
            ] {
                p.rect_filled(region, 0, Color32::from_black_alpha(130));
            }
            p.rect_stroke(rect, 2, Stroke::new(2.0_f32, WHITE), StrokeKind::Outside);
            center(&p, rect, &area.size(), 20., WHITE);
            if up && !esc {
                if area.w >= 64 && area.h >= 64 {
                    self.restore_area = None;
                    self.area = Some(area);
                    finish = true;
                }
                self.anchor = None;
            }
        } else {
            p.rect_filled(bounds, 0, Color32::from_black_alpha(65));
            let hint = Rect::from_center_size(pos2(bounds.center().x, 55.), vec2(475., 50.));
            p.rect_filled(hint, 14, INK);
            center(
                &p,
                hint,
                "Drag to select an area   •   Esc to cancel",
                19.,
                WHITE,
            );
        }
        if finish {
            self.anchor = None;
            self.image = None;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
    }
    fn poll(&mut self, ctx: &Context) {
        if let Some(Ok(result)) = self.scan.as_ref().map(|rx| rx.try_recv()) {
            self.scan = None;
            match result {
                Ok(d) => {
                    // Keep named selections if unplugged so Refresh can reconnect them.
                    self.devices = d;
                }
                Err(e) => self.error = e,
            }
        }
        if let Some(Ok(result)) = self.shot.as_ref().map(|rx| rx.try_recv()) {
            self.shot = None;
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            if let Ok(img) = result {
                self.image = Some(ctx.load_texture("desktop", img, TextureOptions::LINEAR));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
            } else {
                self.placing = None;
                self.error = result.unwrap_err();
            }
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if let Some(session) = &self.session {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.closing = true;
                self.saving = true;
                session.stop();
            }
            while let Ok(event) = session.events.try_recv() {
                match event {
                    Event::Elapsed(seconds) => self.elapsed = Some(seconds),
                    Event::Paused(paused) => {
                        self.paused = paused;
                        if paused {
                            self.texture = None;
                        }
                    }
                    Event::Done(result) => {
                        self.session = None;
                        self.border = None;
                        self.elapsed = None;
                        self.paused = false;
                        self.saving = false;
                        match result {
                            Ok(path) => self.last = Some(path),
                            Err(e) => self.error = e,
                        }
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                        if self.closing {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        break;
                    }
                }
            }
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.handle_controls(ctx);
        self.poll(ctx);
        let counting = self.controls.active();
        let busy = self.session.is_some() || counting;
        if !busy
            && let Some(selected) = self.area
            && self.image.is_none()
            && self.shot.is_none()
        {
            if self.border.is_none() {
                self.border = border::Border::new(selected, false);
            }
            if let Some(frame) = &self.border {
                self.area = Some(frame.sync(false));
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        } else if !busy {
            self.border = None;
        }
        self.controls.shortcuts(
            self.session.is_some() && !self.saving,
            !busy && self.border.is_some(),
        );
        if self.session.is_some()
            && let Some(border) = &self.border
        {
            border.timer(self.elapsed.unwrap_or(0), self.paused);
        }
        let live =
            !self.paused && self.excluded && self.border.as_ref().is_some_and(|f| f.excluded);
        let visible = !ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        self.desktop
            .sync(ctx, self.area.filter(|_| live && visible));
        let area = self.area.unwrap_or_else(Region::screen);
        if let Some(session) = &self.session {
            session.feed.texture(ctx, &mut self.texture);
        } else if !counting {
            if self.camera.sync(&self.cam, true) || self.camera.failed {
                self.texture = None;
            }
            self.microphone.sync(&self.mic, false);
            self.camera.feed.texture(ctx, &mut self.texture);
        }
        if self.cam.is_some() || self.mic.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        if self.image.is_some() {
            if self.placing.is_some() {
                self.place(ctx, area);
            } else {
                self.select(ctx);
            }
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let p = ui.painter().clone();
                if let Some(check)=&mut self.check{
                    let mic=if self.mic.is_none(){Err("Choose a microphone on the main screen to check its level.")}
                        else if self.microphone.failed{Err("Microphone unavailable. Check the connection and refresh devices.")}
                        else{Ok(self.microphone.feed.level().filter(|db|*db> -60.).unwrap_or(f32::NEG_INFINITY))};
                    if check.draw(ui,&mut self.gains,mic){self.check=None;}
                    return;
                }
                p.rect_filled(r(24., 19., 38., 38.), 13, VIOLET);
                p.circle_stroke(pos2(43., 38.), 10., Stroke::new(3.0_f32, WHITE));
                p.circle_filled(pos2(43., 38.), 5., WHITE);
                label(&p, 72., 37., "CastCue", 25., INK);
                if self.cam.is_some() || self.area.is_some() || !self.controls.hot {
                    label(
                        &p,
                        205.,
                        38.,
                        if !self.controls.hot {"Shortcut unavailable".into()} else if busy {format!("{} × {}    •    Ctrl + Shift + S", area.w, area.h)} else {format!("{} × {}",area.w,area.h)},
                        15.,
                        MUTED,
                    );
                }
                if !busy && self.shot.is_none() && button(ui,r(453.,18.,152.,40.),"Sound check",LILAC,VIOLET){
                    self.check=Some(mixer::Check::new(self.computer_sound));
                }
                if button(ui, r(617., 18., 159., 40.), "My recordings", LILAC, VIOLET)
                    && (std::fs::create_dir_all(folder()).is_err()
                        || std::process::Command::new("explorer.exe")
                            .arg(folder())
                            .spawn()
                            .is_err())
                {
                    self.error = "Couldn't open the recordings folder.".into();
                }
                p.rect_filled(r(24., 88., 432., 315.), 21, WHITE);
                p.rect_filled(r(470., 88., 306., 315.), 21, WHITE);
                self.draw_preview(ui,area,busy,live);
                if self.mic.is_some() {
                    self.meter(&p);
                }

                ui.add_enabled_ui(!busy && self.shot.is_none(), |ui| {
                    let active = self.area.is_none();
                    if button(
                        ui,
                        r(40., 345., 193., 42.),
                        "Full screen",
                        if active { VIOLET } else { BG },
                        if active { WHITE } else { INK },
                    ) {
                        self.restore_area=None;
                        self.area = None;
                        self.border = None;
                        self.desktop.sync(ctx, None);
                    }
                    if button(
                        ui,
                        r(247., 345., 193., 42.),
                        if active { "Select area" } else { "Change area" },
                        if active { BG } else { VIOLET },
                        if active { INK } else { WHITE },
                    ) {
                        self.pick(ctx);
                    }
                    device(ui, 125., "Microphone", &self.devices.mics, &mut self.mic);
                    device(ui, 232., "Camera", &self.devices.cams, &mut self.cam);
                    if self.cam.is_some() {
                        if button(
                            ui,
                            r(482., 307., 282., 34.),
                            if self.camera.failed {
                                if preview::camera_busy(&self.camera.detail) {
                                    "Camera busy • Retry now"
                                } else {
                                    "Camera unavailable • Retry"
                                }
                            } else {
                                "Place camera on screen"
                            },
                            LILAC,
                            VIOLET,
                        ) {
                            if self.camera.failed {
                                self.camera.reset();
                            } else {
                                self.placing = Some(self.editor.placement);
                                self.pick(ctx);
                            }
                        }
                    } else {
                        label(&p, 483., 323., "Add your face to the video", 14., MUTED);
                    }
                    ui.scope_builder(UiBuilder::new().max_rect(r(483.,349.,170.,38.)), |ui|{
                        ui.spacing_mut().interact_size.y=38.;
                        ui.spacing_mut().icon_width=20.;
                        ui.spacing_mut().icon_spacing=8.;
                        ui.checkbox(&mut self.computer_sound,RichText::new("Computer sound").size(15.).color(INK))
                            .on_hover_text("Record audio playing through the default Windows output, even with the microphone off.");
                    });
                    if button(
                        ui,
                        r(658., 349., 106., 38.),
                        if self.scan.is_some() {
                            "Scanning..."
                        } else {
                            "Refresh"
                        },
                        BG,
                        VIOLET,
                    ) && self.scan.is_none()
                    {
                        self.camera.reset();
                        self.microphone.reset();
                        self.refresh(ctx);
                    }
                });
                let action = if self.saving {
                    if self.gains.echo_cancel && self.mic.is_some() && self.computer_sound {
                        "Reducing echo..."
                    } else {
                        "Saving..."
                    }
                } else if counting {
                    "Cancel countdown"
                } else if busy {
                    "Stop recording"
                } else {
                    "Start recording"
                };
                let rect = if self.session.is_some() {
                    let label = if self.paused { "Resume" } else { "Pause" };
                    if !self.saving && button(ui, r(135., 426., 202., 58.), label, VIOLET, WHITE) {
                        self.pause();
                    }
                    r(355., 426., 290., 58.)
                } else {
                    r(255., 426., 290., 58.)
                };
                let clicked = button(
                    ui,
                    rect,
                    action,
                    if busy {
                        Color32::from_rgb(195, 45, 74)
                    } else {
                        VIOLET
                    },
                    WHITE,
                );
                if busy {
                    p.rect_filled(r(rect.left()+31., 448., 14., 14.), 3, WHITE);
                } else {
                    p.circle_filled(pos2(293., 455.), 8., WHITE);
                }
                if clicked { self.toggle(ctx,false); }
                let status = r(20., 491., 760., 34.);
                if self.camera.failed && self.cam.is_some() {
                    let hint = if preview::camera_busy(&self.camera.detail) {
                        "Another app may be using the camera. Close it or disable its video. Retrying every 5 seconds."
                    } else {
                        "Check the camera connection and Windows camera permissions, then retry."
                    };
                    center(&p,status,hint,14.,Color32::from_rgb(172,39,62));
                    ui.interact(status,Id::new("camera-error"),Sense::hover())
                        .on_hover_text(&self.camera.detail);
                } else if !self.error.is_empty() {
                    let short: String = self.error.chars().take(93).collect();
                    center(&p, status, &short, 14., Color32::from_rgb(172, 39, 62));
                    ui.interact(status, Id::new("error"), Sense::hover())
                        .on_hover_text(&self.error);
                } else if let Some(path) = &self.last {
                    if button(
                        ui,
                        r(249., 493., 302., 34.),
                        "Saved!   Play your recording",
                        LILAC,
                        VIOLET,
                    ) {
                        let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
                    }
                } else {
                    let msg = match self.elapsed {
                        Some(seconds)=>format!("{}   {}    •    {}",
                            if self.saving{"Saving"}else if self.paused{"Paused"}else{"Recording"},
                            border::clock(seconds),
                            if self.controls.pause_hot(){"Ctrl + Shift + P to pause or resume"}else{"Use the buttons on the frame"}),
                        None if counting => "Click the countdown to cancel.".into(),
                        None if busy => "Starting capture...".into(),
                        None if self.area.is_some() && self.controls.maximize_hot() => "Double-click the size label or press Ctrl + Shift + M to maximize or restore.".into(),
                        None if self.area.is_some() => "Drag the size label to move. Double-click it to maximize or restore.".into(),
                        None if self.cam.is_some() => {
                            "Drag your camera to move it. Pull any corner to resize.".into()
                        }
                        None if self.controls.hot => "Ctrl + Shift + S to start or stop   •   5 second countdown".into(),
                        None => "Use the frame button to stop recording.".into(),
                    };
                    center(&p, status, &msg, 15., MUTED);
                }
            });
        let current = settings::Settings {
            gains: self.gains,
            camera: self.cam.clone(),
            microphone: self.mic.clone(),
            area: self.area,
            restore_area: self.restore_area,
            overlay: self.editor.placement,
            computer_sound: self.computer_sound,
        };
        if let Err(e) = self.prefs.update(current) {
            self.error = format!("Could not save settings. {e}");
        }
    }
}
fn icon() -> IconData {
    let mut rgba = Vec::new();
    for y in 0..64 {
        for x in 0..64 {
            let radius = ((x as f32 - 31.5).powi(2) + (y as f32 - 31.5).powi(2)).sqrt();
            let color = if radius > 31.5 {
                Color32::TRANSPARENT
            } else if radius < 9. || (15. ..20.).contains(&radius) {
                WHITE
            } else {
                VIOLET
            };
            rgba.extend(color.to_array());
        }
    }
    IconData {
        rgba,
        width: 64,
        height: 64,
    }
}
fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_icon(icon())
            .with_inner_size([800., 546.])
            .with_resizable(false)
            .with_maximize_button(false),
        centered: true,
        multisampling: 4,
        ..Default::default()
    };
    eframe::run_native(
        "CastCue",
        options,
        Box::new(|cc| {
            let ctx = &cc.egui_ctx;
            ctx.set_visuals(Visuals::light());
            ctx.style_mut(|s| {
                s.text_styles
                    .insert(TextStyle::Body, FontId::proportional(15.));
                s.visuals.widgets.inactive.bg_fill = BG;
                s.visuals.widgets.inactive.weak_bg_fill = BG;
                s.visuals.widgets.inactive.fg_stroke.color = INK;
                s.visuals.widgets.inactive.corner_radius = 10.into();
                s.visuals.selection.bg_fill = LILAC;
            });
            let prefs = settings::Store::load();
            let mut app = App {
                gains: prefs.current.gains,
                cam: prefs.current.camera.clone(),
                mic: prefs.current.microphone.clone(),
                area: prefs.current.area,
                restore_area: prefs.current.restore_area,
                computer_sound: prefs.current.computer_sound,
                prefs,
                excluded: border::exclude(cc),
                controls: controls::Controls::new(ctx),
                ..Default::default()
            };
            app.editor.placement = app.prefs.current.overlay;
            app.refresh(ctx);
            Ok(Box::new(app))
        }),
    )
}
