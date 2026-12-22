//! What the app keeps in memory: settings, adapters, the last detection, terminal sessions.

use acb_core::adapters::{self, Adapter, Kind};
use acb_core::detect::{self, Found};
use acb_core::settings::{Paths, Settings};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub paths: Paths,
    pub settings: Mutex<Settings>,
    pub settings_warning: Option<String>,
    pub logs: Mutex<acb_core::board::RecentCache>,
    pub adapters: Mutex<Vec<Adapter>>,
    pub found: Mutex<Vec<Found>>,
    pub ptys: Mutex<HashMap<u32, crate::pty::Session>>,
    pub next_pty: AtomicU32,
    /// Notification keys already shown (so each event notifies once).
    pub seen: Mutex<HashSet<String>>,
    pub seeded: AtomicBool,
    /// Chat id -> stop flag
    pub chats: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// Board name -> plan status line ("claude planning 1218.3 ...")
    pub plans: Mutex<BTreeMap<String, String>>,
    /// Allowed directories and files for the `preview://` protocol.
    pub preview: Mutex<crate::preview::PreviewScope>,
}

impl AppState {
    pub fn new() -> Self {
        let paths = Paths::detect().adopt_old_folder();
        let (settings, settings_warning) = Settings::load_checked(&paths);
        let adapters = adapters::load_all(&paths);
        let _ = acb_core::library::seed(&paths);
        AppState {
            paths,
            settings: Mutex::new(settings),
            settings_warning,
            logs: Mutex::default(),
            adapters: Mutex::new(adapters),
            found: Mutex::new(vec![]),
            ptys: Mutex::new(HashMap::new()),
            next_pty: AtomicU32::new(1),
            seen: Mutex::new(HashSet::new()),
            seeded: AtomicBool::new(false),
            chats: Mutex::new(HashMap::new()),
            plans: Mutex::new(BTreeMap::new()),
            preview: Mutex::new(crate::preview::PreviewScope::default()),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn adapters(&self) -> Vec<Adapter> {
        self.adapters.lock().unwrap().clone()
    }

    pub fn reload_adapters(&self) {
        *self.adapters.lock().unwrap() = adapters::load_all(&self.paths);
    }

    /// Runs detection (fast: no version calls) when nothing is cached yet.
    pub fn found(&self) -> Vec<Found> {
        {
            let f = self.found.lock().unwrap();
            if !f.is_empty() {
                return f.clone();
            }
        }
        self.detect(false)
    }

    pub fn detect(&self, full: bool) -> Vec<Found> {
        let s = self.settings();
        let a = self.adapters();
        let f = detect::detect_all(&a, &s, &detect::Options { versions: full, server_models: true });
        *self.found.lock().unwrap() = f.clone();
        f
    }

    /// adapter id -> program path, for every agent found (or set by hand in settings).
    pub fn exes(&self) -> BTreeMap<String, String> {
        let s = self.settings();
        let mut m: BTreeMap<String, String> = self.found().into_iter().filter(|f| f.kind == Kind::Cli).filter_map(|f| f.exe.map(|e| (f.id, e))).collect();
        for slot in &s.agents {
            if !slot.exe.is_empty() && std::path::Path::new(&slot.exe).exists() {
                m.insert(slot.adapter.clone(), slot.exe.clone());
            }
        }
        m
    }
}
