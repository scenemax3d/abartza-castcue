use crate::{capture::Area, preview::Placement};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub gains: crate::mixer::Gains,
    pub camera: Option<String>,
    pub microphone: Option<String>,
    pub area: Option<Area>,
    pub restore_area: Option<Area>,
    pub overlay: Placement,
    pub computer_sound: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            gains: Default::default(),
            camera: None,
            microphone: None,
            area: None,
            restore_area: None,
            overlay: Placement::default(),
            computer_sound: true,
        }
    }
}
impl Settings {
    fn fit(mut self, screen: Area) -> Self {
        let fit = |mut a: Area| {
            if a.w < 64 || a.h < 64 || screen.w < 64 || screen.h < 64 {
                return None;
            }
            a.w = a.w.min(screen.w) & !1;
            a.h = a.h.min(screen.h) & !1;
            a.x = a.x.clamp(0, screen.w - a.w);
            a.y = a.y.clamp(0, screen.h - a.h);
            Some(a)
        };
        self.gains.clamp();
        self.area = self.area.and_then(fit);
        self.restore_area = self.restore_area.and_then(fit);
        self.overlay.x = self.overlay.x.clamp(0., 1.);
        self.overlay.y = self.overlay.y.clamp(0., 1.);
        self.overlay.fraction = self.overlay.fraction.clamp(0.12, 1.);
        self
    }
}
#[derive(Default)]
pub struct Store {
    pub current: Settings,
    pending: Option<Instant>,
    path: PathBuf,
}
impl Store {
    pub fn load() -> Self {
        let path = dirs::config_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("CastCue")
            .join("settings.json");
        Self::open(path, Area::screen())
    }
    fn open(path: PathBuf, screen: Area) -> Self {
        let current = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Settings>(&bytes).ok())
            .unwrap_or_default()
            .fit(screen);
        Self {
            current,
            pending: None,
            path,
        }
    }
    pub fn update(&mut self, next: Settings) -> io::Result<()> {
        if next != self.current {
            self.current = next;
            self.pending = Some(Instant::now());
        }
        if self
            .pending
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(300))
        {
            self.flush()?;
        }
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.pending.take().is_none() {
            return Ok(());
        }
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let temp = self
            .path
            .with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec_pretty(&self.current)?)?;
        fs::rename(temp, &self.path)
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_audio_settings_enable_echo_cancellation() {
        let settings: Settings =
            serde_json::from_str(r#"{"gains":{"microphone":6,"computer":-6}}"#).unwrap();
        assert!(settings.gains.echo_cancel);
        assert_eq!(settings.gains.microphone, 6);
        assert_eq!(settings.gains.computer, -6);
    }
    #[test]
    fn remembers_changes_even_when_closed_during_a_drag() {
        let path = std::env::temp_dir().join(format!(
            "castcue-settings-{}-{}.json",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        let screen = Area {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let mut store = Store::open(path.clone(), screen);
        assert!(store.current.computer_sound);
        let settings = Settings {
            gains: crate::mixer::Gains {
                echo_cancel: false,
                ..crate::mixer::Gains::VOICE_FIRST
            },
            camera: Some("Camera".into()),
            microphone: Some("Mic".into()),
            computer_sound: false,
            area: Some(screen),
            restore_area: Some(Area {
                x: 1000,
                y: 300,
                w: 800,
                h: 400,
            }),
            overlay: Placement {
                x: 0.2,
                y: 0.1,
                fraction: 0.4,
            },
        };
        store.update(settings.clone()).unwrap();
        drop(store);
        let mut reopened = Store::open(path.clone(), screen);
        assert_eq!(reopened.current, settings);
        let small = Area {
            x: 0,
            y: 0,
            w: 640,
            h: 480,
        };
        let clipped = Store::open(path.clone(), small);
        assert_eq!(clipped.current.area, Some(small));
        assert_eq!(
            clipped.current.restore_area,
            Some(Area {
                x: 0,
                y: 80,
                w: 640,
                h: 400
            })
        );
        reopened.update(Settings::default()).unwrap();
        drop(reopened);
        assert_eq!(
            Store::open(path.clone(), screen).current,
            Settings::default()
        );
        fs::remove_file(path).unwrap();
    }
}
