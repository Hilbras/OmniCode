//! Shared fake-clock harness for cron service integration tests.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use omnicode_cron::{Clock, CronConfig, CronEvent, CronFile, CronFire, CronService, ManualClock};
use tempfile::TempDir;

/// Timestamp in ms for a civil datetime in an IANA timezone.
pub fn ms(y: i16, mo: i8, d: i8, h: i8, mi: i8, s: i8, tz_name: &str) -> i64 {
    let tz = TimeZone::get(tz_name).unwrap();
    DateTime::new(y, mo, d, h, mi, s, 0)
        .unwrap()
        .to_zoned(tz)
        .unwrap()
        .timestamp()
        .as_millisecond()
}

pub fn utc(y: i16, mo: i8, d: i8, h: i8, mi: i8, s: i8) -> i64 {
    ms(y, mo, d, h, mi, s, "UTC")
}

pub struct Harness {
    _dir: TempDir,
    pub home: PathBuf,
    pub session: String,
    pub clock: Arc<ManualClock>,
    pub fires: Arc<Mutex<Vec<CronFire>>>,
    pub events: Arc<Mutex<Vec<CronEvent>>>,
    pub failure: Arc<Mutex<Option<String>>>,
}

impl Harness {
    pub fn new(start_ms: i64) -> Self {
        let dir = TempDir::new().unwrap();
        let home = dir.path().to_path_buf();
        Self {
            _dir: dir,
            home,
            session: "sess-owner".to_string(),
            clock: Arc::new(ManualClock::new(start_ms)),
            fires: Arc::new(Mutex::new(Vec::new())),
            events: Arc::new(Mutex::new(Vec::new())),
            failure: Arc::new(Mutex::new(None)),
        }
    }

    pub fn at(&self, now_ms: i64) {
        self.clock.set(now_ms);
    }

    pub fn advance(&self, delta_ms: i64) {
        self.clock.advance(delta_ms);
    }

    pub fn set_failure(&self, message: Option<&str>) {
        *self.failure.lock().unwrap() = message.map(str::to_string);
    }

    pub fn service_with(&self, mutate: impl FnOnce(&mut CronConfig), owner: &str) -> CronService {
        let mut config = CronConfig {
            no_jitter: true,
            timezone: Some("UTC".to_string()),
            ..CronConfig::default()
        };
        mutate(&mut config);
        let clock: Arc<dyn Clock> = self.clock.clone();
        let fires = Arc::clone(&self.fires);
        let events = Arc::clone(&self.events);
        let failure = Arc::clone(&self.failure);
        let dispatcher = Arc::new(move |fire: CronFire| {
            fires.lock().unwrap().push(fire);
            if let Some(err) = failure.lock().unwrap().clone() {
                Err(err)
            } else {
                Ok(())
            }
        });
        let sink = Arc::new(move |event: CronEvent| {
            events.lock().unwrap().push(event);
        });
        CronService::new(&self.home, &self.session, config, clock, owner, dispatcher)
            .with_event_sink(sink)
    }

    pub fn service(&self) -> CronService {
        self.service_with(|_| {}, "owner-a")
    }

    pub fn fires(&self) -> Vec<CronFire> {
        self.fires.lock().unwrap().clone()
    }

    pub fn events(&self) -> Vec<CronEvent> {
        self.events.lock().unwrap().clone()
    }

    pub fn clear_events(&self) {
        self.events.lock().unwrap().clear();
    }

    pub fn load(&self, service: &CronService) -> CronFile {
        service.store().load().unwrap()
    }

    pub fn save(&self, service: &CronService, file: &CronFile) {
        service.store().save(file).unwrap();
    }
}
