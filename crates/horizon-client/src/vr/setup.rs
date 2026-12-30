//! VR setup: the account / game files / preparation flow before the resource loader.
//!
//! When `horizon-resources.json` is missing on a clean Quest, the VR boot screen shows this
//! controller instead of starting `spawn_loader` straight away. The flow mirrors
//! the Android setup module without winit or the touch UI:
//!
//! 1. [`SetupPhase::NeedSignIn`]: sign in with Microsoft's device code
//!    (`accounts::sign_in`), choose the offline option (`accounts::add_offline`) or import a
//!    package already in the inbox (a `.zip` holding `horizon-resources.json`,
//!    packs or a world).
//! 2. After `State::SignedIn` / `State::OfflineProfile`, [`VrSetup::poll`] calls
//!    `accounts::download_files()` once (`Files::Checking` -> `Downloading` -> `Ready`).
//! 3. When the official files are `Ready` and the prepared resources are not, `poll` calls
//!    `preparer::start(root)` once (`Stage::Idle` -> `Java` -> `Unpacking` -> `Preparing` ->
//!    `Done` / `Failed`).
//! 4. `Stage::Done` with [`resources_ready`] clears the preparer marker and reports
//!    [`SetupPhase::Ready`]. Failures become [`SetupPhase::Failed`] and [`VrSetup::retry`]
//!    repeats the failed step.
//!
//! [`crate::accounts`] wraps the in-repo `horizon-account` crate (Microsoft device-code
//! sign-in with Horizon's own app configuration, official-file download) and preparation uses
//! `horizon-prepare` with the APK's Android launchers (`preparer.rs`, `horizon_account::java`).
//! Every live touchpoint goes through [`SetupBackend`] / [`LiveSetupBackend`].
//!
//! Presentation is textual for now: [`VrSetup::status_lines`] / [`SetupText`] feed
//! `ui_theme::draw_boot` in `boot_frame` until the spatial quad-layer UI lands. [`Action`] is
//! mapped from the controller frame by [`action_from_frames`] /
//! [`action_from_input_state`] / [`action_from_control_output`] / [`VrSetupInput`]:
//!
//! * **A** or **right trigger** -> [`Action::Confirm`] (sign in on the start screen, play
//!   offline on the confirmation screen, import the offered package, retry after a failure);
//! * **B** -> [`Action::Back`] (cancel sign-in/download, leave the offline prompt, dismiss the
//!   import offer);
//! * **left stick down** -> [`Action::Offline`];
//! * **right stick down** -> [`Action::Import`] (imports the next inbox package, scanning the
//!   inbox first if needed);
//! * **Y** -> [`Action::Retry`] (and Confirm also retries on a failure screen).
//!
//! # Pending integration in `game/runtime/vr.rs`
//!
//! This module deliberately does not edit `game/runtime/vr.rs`. The exact wiring is:
//!
//! 1. In `run_vr_inner`, after the boot renderer/atlas are built and **before**
//!    `startup_menu::spawn_loader` (around the current line 832), if
//!    `!vr::setup::resources_ready(&vanilla_root)`, create
//!    `let mut setup = vr::setup::VrSetup::new(vanilla_root.clone(), vec![import::inbox_dir()]);`
//!    (add any other inbox folders the activity copies packages into) and keep an
//!    `Option<VrSetup>`/setup input state for the loading loop.
//! 2. In the loading loop, before `spawn_loader`, when the setup is present: call
//!    `let phase = setup.poll();` each frame (and while background-paused keep draining
//!    lifecycle/XR session events as the loop already does). Draw `setup.status_lines()` with
//!    `ui_theme::draw_boot` on `HudAtlas::boot` via the `boot_frame` helper (pass the lines as
//!    the status/log lines; `setup.status_lines()` already includes the title, code/link,
//!    progress percent, actions and control hint). Map input from the retained
//!    `VrInputFrame` with [`VrSetupInput::update`] (or reuse [`action_from_input_state`] with the
//!    existing `VrInputState`) and call `setup.apply_action(action)` on `Some(action)`.
//! 3. Only when `phase == SetupPhase::Ready` (or `resources_ready` was already true) continue to
//!    `startup_menu::spawn_loader(&options, &settings, &vanilla_root, started, &progress)` and
//!    the existing loading loop. Do **not** call `setup.drop_downloads()` before the loader has
//!    loaded the prepared resources and the `Game` has started; the current
//!    `preparer::drop_downloads(&vanilla_root)` after `start_game` (or `setup.drop_downloads()`
//!    there) is the right point.
//! 4. `setup.clear_preparer_if_done()` is already invoked when `poll` sees `Stage::Done` plus
//!    ready resources, so the next start sees `Stage::Idle`.
//!
//! A virtual keyboard for choosing the offline name, the spatial quad UI and the account
//! provider selector (Ely.by) remain future work; the offline confirmation uses
//! [`DEFAULT_OFFLINE_NAME`] unless changed with [`VrSetup::set_offline_name`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use horizon_xr::input::{InputConfig, VrButton, VrHand, VrInputFrame};

use super::input::{TAP_BACK, TAP_CONFIRM, VrControlOutput, VrInputState};
use crate::accounts::{self, Files, State};
use crate::import::{self, Kind, Places};
use crate::preparer::{self, Stage};

/// Offline profile name used by the textual VR setup until a keyboard asks for one.
pub const DEFAULT_OFFLINE_NAME: &str = "Player";

/// How often the controller re-scans the inbox folders on the VR frame thread.
const INBOX_SCAN_INTERVAL: Duration = Duration::from_millis(500);
/// How far a stick must move down to pick the offline / import shortcut.
const STICK_DOWN_THRESHOLD: f32 = 0.6;
/// Analog trigger level that confirms, matching the default input threshold.
const TRIGGER_CONFIRM_THRESHOLD: f32 = 0.5;

/// Whether `root` holds usable prepared resources: `horizon-resources.json` exists, is not
/// empty/whitespace, parses as JSON, and no top-level `.json` file is empty (the same damage
/// check `game/runtime/loading_screen.rs::damaged_prepared` applies before loading).
///
/// A damaged or partial folder returns `false`, so the setup flow runs instead of handing a
/// broken resource tree to the loader.
pub fn resources_ready(root: &Path) -> bool {
    let manifest = root.join("horizon-resources.json");
    let Ok(bytes) = std::fs::read(&manifest) else {
        return false;
    };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return false;
    }
    if serde_json::from_slice::<serde_json::Value>(&bytes).is_err() {
        return false;
    }
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(_) => return false,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension() == Some(std::ffi::OsStr::new("json"))
            && std::fs::metadata(&path).is_ok_and(|meta| meta.is_file() && meta.len() == 0)
        {
            return false;
        }
    }
    true
}

/// Account part of [`SetupSignals`]: a plain mirror of [`accounts::State`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AccountSignal {
    #[default]
    Offline,
    Resuming,
    Starting,
    Progress(String),
    Code {
        code: String,
        link: String,
    },
    SignedIn(String),
    OfflineProfile(String),
    Failed(String),
}

impl From<State> for AccountSignal {
    fn from(state: State) -> Self {
        match state {
            State::Offline => AccountSignal::Offline,
            State::Resuming => AccountSignal::Resuming,
            State::Starting => AccountSignal::Starting,
            State::Progress(stage) => AccountSignal::Progress(crate::lang::get(stage.key())),
            State::Code { code, link } => AccountSignal::Code { code, link },
            State::SignedIn(account) => AccountSignal::SignedIn(account.name),
            State::OfflineProfile(name) => AccountSignal::OfflineProfile(name),
            State::Failed(message) => AccountSignal::Failed(message),
        }
    }
}

/// Official-files part of [`SetupSignals`]: a plain mirror of [`accounts::Files`] without
/// `Instant` (the live progress timestamps are only used by the touch setup UI).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FilesSignal {
    #[default]
    Missing,
    Checking,
    Downloading {
        files: usize,
        files_total: usize,
        bytes: u64,
        bytes_total: u64,
    },
    Ready,
    Failed(String),
}

impl From<Files> for FilesSignal {
    fn from(files: Files) -> Self {
        match files {
            Files::Missing => FilesSignal::Missing,
            Files::Checking => FilesSignal::Checking,
            Files::Downloading(progress) => FilesSignal::Downloading {
                files: progress.files,
                files_total: progress.files_total,
                bytes: progress.bytes,
                bytes_total: progress.bytes_total,
            },
            Files::Ready => FilesSignal::Ready,
            Files::Failed(message) => FilesSignal::Failed(message),
        }
    }
}

/// Preparer part of [`SetupSignals`]: a plain mirror of [`preparer::Stage`] without the
/// untestable `Instant`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PrepareSignal {
    #[default]
    Idle,
    /// Fetching the Java runtime: bytes done and total.
    Java {
        done: u64,
        total: u64,
    },
    Unpacking,
    Preparing(String),
    Done,
    Failed(String),
}

impl From<Stage> for PrepareSignal {
    fn from(stage: Stage) -> Self {
        match stage {
            Stage::Idle => PrepareSignal::Idle,
            Stage::Java(done, total, _) => PrepareSignal::Java { done, total },
            Stage::Unpacking => PrepareSignal::Unpacking,
            Stage::Preparing(line) => PrepareSignal::Preparing(line),
            Stage::Done => PrepareSignal::Done,
            Stage::Failed(message) => PrepareSignal::Failed(message),
        }
    }
}

/// The pure inputs the phase fold reads (accounts, files and preparer), suitable for host
/// tests and for mocking through [`SetupBackend`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupSignals {
    pub account: AccountSignal,
    pub files: FilesSignal,
    pub preparer: PrepareSignal,
}

/// Which screen/step the VR setup shows.
#[derive(Clone, Debug, PartialEq)]
pub enum SetupPhase {
    /// Prepared resources are valid; continue to the resource loader.
    Ready,
    /// Start screen: sign in, play offline or import a package.
    NeedSignIn,
    /// Sign-in is starting, renewing or talking to the provider.
    SigningIn,
    /// The player completes Microsoft's device-code flow at `link` with `code`.
    DeviceCode { code: String, link: String },
    /// Official files are being checked/downloaded; `progress` is a `0.0..=1.0` fraction.
    Downloading { label: String, progress: f32 },
    /// `horizon-prepare` (or Java staging) is working; `line` is its latest progress line.
    Preparing { line: String },
    /// A package is waiting in the inbox for import.
    ImportAvailable {
        path: PathBuf,
        name: String,
        kind: Kind,
        remaining: usize,
    },
    /// Confirmation screen for the offline option before creating an offline profile.
    Offline,
    /// The last step failed; [`VrSetup::retry`] repeats it.
    Failed { message: String },
}

/// A package found in an inbox folder, with the number of other packages behind it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportCandidate {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub remaining: usize,
}

/// UI-only flags needed to fold a [`SetupPhase`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FoldContext {
    /// [`resources_ready`] for the root (the manifest is valid).
    pub resources_ready: bool,
    /// The Offline button was chosen and the confirmation screen is showing.
    pub offline_prompt: bool,
    /// The player cancelled sign-in/download: stay on the start screen rather than
    /// automatically restarting the download.
    pub cancelled: bool,
}

/// Fold the pure signals and UI flags into the phase shown to the player.
///
/// This mirrors the Android setup module's `step`: active preparation wins over the official
/// files, which win over account state; the offline prompt interrupts the start screen; an
/// import offer appears only on the idle start screen.
pub fn fold_phase(
    signals: &SetupSignals,
    ctx: FoldContext,
    import: Option<&ImportCandidate>,
) -> SetupPhase {
    if ctx.resources_ready {
        return SetupPhase::Ready;
    }
    match &signals.preparer {
        PrepareSignal::Java { done, total } => {
            return SetupPhase::Preparing {
                line: java_line(*done, *total),
            };
        }
        PrepareSignal::Unpacking => {
            return SetupPhase::Preparing {
                line: "Unpacking Java…".into(),
            };
        }
        PrepareSignal::Preparing(line) => {
            return SetupPhase::Preparing { line: line.clone() };
        }
        PrepareSignal::Done => {
            return SetupPhase::Failed {
                message: "The prepared game files did not load: horizon-resources.json is \
                          missing or damaged."
                    .into(),
            };
        }
        PrepareSignal::Failed(message) => {
            return SetupPhase::Failed {
                message: message.clone(),
            };
        }
        PrepareSignal::Idle => {}
    }
    match &signals.files {
        FilesSignal::Checking => {
            return SetupPhase::Downloading {
                label: "Checking the game files…".into(),
                progress: 0.0,
            };
        }
        FilesSignal::Downloading { .. } => {
            return SetupPhase::Downloading {
                label: download_label(&signals.files),
                progress: download_fraction(&signals.files).unwrap_or(0.0),
            };
        }
        FilesSignal::Failed(message) => {
            return SetupPhase::Failed {
                message: message.clone(),
            };
        }
        FilesSignal::Ready => {
            return SetupPhase::Preparing {
                line: "Starting the game file preparation…".into(),
            };
        }
        FilesSignal::Missing => {}
    }
    if ctx.offline_prompt {
        return SetupPhase::Offline;
    }
    match &signals.account {
        AccountSignal::Code { code, link } => {
            return SetupPhase::DeviceCode {
                code: code.clone(),
                link: link.clone(),
            };
        }
        AccountSignal::Starting | AccountSignal::Progress(_) | AccountSignal::Resuming => {
            return SetupPhase::SigningIn;
        }
        AccountSignal::Failed(message) => {
            return SetupPhase::Failed {
                message: display_error(message),
            };
        }
        AccountSignal::SignedIn(_) | AccountSignal::OfflineProfile(_) if !ctx.cancelled => {
            return SetupPhase::Downloading {
                label: "Starting the game files download…".into(),
                progress: 0.0,
            };
        }
        AccountSignal::Offline | AccountSignal::SignedIn(_) | AccountSignal::OfflineProfile(_) => {}
    }
    if let Some(candidate) = import {
        return SetupPhase::ImportAvailable {
            path: candidate.path.clone(),
            name: candidate.name.clone(),
            kind: candidate.kind,
            remaining: candidate.remaining,
        };
    }
    SetupPhase::NeedSignIn
}

fn display_error(message: &str) -> String {
    if message.starts_with("horizon.account.") {
        crate::lang::get(message)
    } else {
        message.to_owned()
    }
}

fn java_line(done: u64, total: u64) -> String {
    if total > 0 {
        let percent = (done as f64 / total as f64 * 100.0).clamp(0.0, 100.0);
        format!(
            "Downloading Java · {:.0} of {:.0} MB ({percent:.0}%)",
            done as f64 / 1_000_000.0,
            total as f64 / 1_000_000.0
        )
    } else {
        "Downloading Java".into()
    }
}

fn download_fraction(files: &FilesSignal) -> Option<f32> {
    match files {
        FilesSignal::Downloading {
            files,
            files_total,
            bytes,
            bytes_total,
        } => {
            if *bytes_total > 0 {
                Some((*bytes as f64 / *bytes_total as f64).clamp(0.0, 1.0) as f32)
            } else if *files_total > 0 {
                Some((*files as f64 / *files_total as f64).clamp(0.0, 1.0) as f32)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn download_label(files: &FilesSignal) -> String {
    match files {
        FilesSignal::Downloading {
            files,
            files_total,
            bytes,
            bytes_total,
        } => {
            if *bytes_total > 0 {
                format!(
                    "{:.0} of {:.0} MB · {} of {} files",
                    *bytes as f64 / 1_000_000.0,
                    *bytes_total as f64 / 1_000_000.0,
                    files,
                    files_total
                )
            } else {
                format!("{files} of {files_total} files")
            }
        }
        FilesSignal::Checking => "Checking the game files…".into(),
        _ => String::new(),
    }
}

/// Where the live setup backend writes and reads. All calls into `accounts`, `preparer` and
/// `import` go through this trait so tests can substitute a mock and the account backend can change
/// by Horizon's own OAuth/Horizon account flow (`CLIENT_ID` of our own) without touching the
/// phase machine, and so host tests can substitute a pure mock.
pub trait SetupBackend {
    fn account(&self) -> AccountSignal;
    fn files(&self) -> FilesSignal;
    fn preparer(&self) -> PrepareSignal;

    fn sign_in(&mut self);
    fn cancel_sign_in(&mut self);
    fn cancel_download(&mut self);
    fn add_offline(&mut self, name: &str);
    fn download_files(&mut self);
    fn start_preparer(&mut self, resources: &Path);
    fn clear_preparer(&mut self);
    /// Release the fetched official files once the prepared resources have loaded.
    fn drop_downloads(&mut self, resources: &Path);

    fn classify(&self, path: &Path) -> (Kind, String);
    fn places(&self, resources: &Path) -> Places;
    fn install(
        &mut self,
        path: &Path,
        name: &str,
        places: &Places,
    ) -> Result<import::Installed, String>;
}

/// The real backend used on Android / desktop: [`crate::accounts`] (backed by the in-repo
/// `horizon-account` crate, configured with `HORIZON_MSA_CLIENT_ID`),
/// `preparer` uses `horizon-prepare` and the Android launchers shipped by the APK.
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveSetupBackend;

impl SetupBackend for LiveSetupBackend {
    fn account(&self) -> AccountSignal {
        accounts::state().into()
    }

    fn files(&self) -> FilesSignal {
        accounts::files().into()
    }

    fn preparer(&self) -> PrepareSignal {
        preparer::stage().into()
    }

    fn sign_in(&mut self) {
        accounts::sign_in();
    }

    fn cancel_sign_in(&mut self) {
        accounts::cancel();
    }

    fn cancel_download(&mut self) {
        accounts::cancel_download();
    }

    fn add_offline(&mut self, name: &str) {
        accounts::add_offline(name.to_owned());
    }

    fn download_files(&mut self) {
        accounts::download_files();
    }

    fn start_preparer(&mut self, resources: &Path) {
        preparer::start(resources.to_path_buf());
    }

    fn clear_preparer(&mut self) {
        preparer::clear();
    }

    fn drop_downloads(&mut self, resources: &Path) {
        // Deferred worker + sounds guard (`accounts::drop_files` happens inside
        // `preparer::drop_downloads`).
        preparer::drop_downloads(resources);
    }

    fn classify(&self, path: &Path) -> (Kind, String) {
        import::classify(path)
    }

    fn places(&self, resources: &Path) -> Places {
        Places {
            game: crate::logging::game_home(),
            resources: resources.to_path_buf(),
        }
    }

    fn install(
        &mut self,
        path: &Path,
        name: &str,
        places: &Places,
    ) -> Result<import::Installed, String> {
        import::install(path, name, places)
    }
}

/// Controller for the VR setup flow. Owns the phase, the one-shot transition latches
/// (download/preparer started), the inbox scan and the backend calls.
pub struct VrSetup<B: SetupBackend = LiveSetupBackend> {
    backend: B,
    resources_root: PathBuf,
    inbox_dirs: Vec<PathBuf>,
    phase: SetupPhase,
    cancelled: bool,
    offline_prompt: bool,
    offline_name: String,
    /// The automatic download (SignedIn/OfflineProfile + Files::Missing) was started once.
    download_requested: bool,
    /// The automatic preparation (Files::Ready + preparer Idle) was started once.
    prepare_started: bool,
    candidates: Vec<ImportCandidate>,
    /// Packages dismissed or already imported, so the inbox scan does not offer them again.
    ignored_imports: Vec<PathBuf>,
    local_failure: Option<String>,
    last_import_failed: Option<PathBuf>,
    notice: Option<String>,
    last_inbox_scan: Option<Instant>,
    sign_in_detail: Option<String>,
    downloads_released: bool,
}

impl VrSetup<LiveSetupBackend> {
    /// Create the live controller over `resources_root` (the prepared-resources folder) and
    /// the folders scanned for `.zip` packages.
    pub fn new(resources_root: PathBuf, inbox_dirs: Vec<PathBuf>) -> Self {
        Self::with_backend(LiveSetupBackend, resources_root, inbox_dirs)
    }
}

impl<B: SetupBackend> VrSetup<B> {
    /// Create a controller with an explicit backend (host tests, or a future Horizon auth
    /// backend).
    pub fn with_backend(backend: B, resources_root: PathBuf, inbox_dirs: Vec<PathBuf>) -> Self {
        Self {
            backend,
            resources_root,
            inbox_dirs,
            phase: SetupPhase::NeedSignIn,
            cancelled: false,
            offline_prompt: false,
            offline_name: DEFAULT_OFFLINE_NAME.to_owned(),
            download_requested: false,
            prepare_started: false,
            candidates: Vec::new(),
            ignored_imports: Vec::new(),
            local_failure: None,
            last_import_failed: None,
            notice: None,
            last_inbox_scan: None,
            sign_in_detail: None,
            downloads_released: false,
        }
    }

    pub fn resources_root(&self) -> &Path {
        &self.resources_root
    }

    pub fn inbox_dirs(&self) -> &[PathBuf] {
        &self.inbox_dirs
    }

    pub fn phase(&self) -> &SetupPhase {
        &self.phase
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn offline_name(&self) -> &str {
        &self.offline_name
    }

    pub fn set_offline_name(&mut self, name: impl Into<String>) {
        self.offline_name = name.into();
    }

    pub fn with_offline_name(mut self, name: impl Into<String>) -> Self {
        self.offline_name = name.into();
        self
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Capture the live (or mock) signals in the pure [`SetupSignals`] form.
    pub fn signals(&self) -> SetupSignals {
        SetupSignals {
            account: self.backend.account(),
            files: self.backend.files(),
            preparer: self.backend.preparer(),
        }
    }

    /// Advance the setup: refresh the inbox when due, run the automatic download/preparation
    /// transitions, clear the preparer marker when done, and fold the new phase.
    pub fn poll(&mut self) -> SetupPhase {
        if resources_ready(&self.resources_root) {
            self.clear_preparer_if_done();
            self.phase = SetupPhase::Ready;
            self.sign_in_detail = None;
            return self.phase.clone();
        }
        self.refresh_inbox_if_due();
        let mut signals = self.signals();

        // After SignedIn/OfflineProfile: start the official-file download once, unless the
        // player cancelled it and has not chosen an account action again.
        let account_wants_files = matches!(
            &signals.account,
            AccountSignal::SignedIn(_) | AccountSignal::OfflineProfile(_)
        );
        if account_wants_files
            && matches!(&signals.files, FilesSignal::Missing)
            && !self.cancelled
            && !self.download_requested
        {
            self.backend.download_files();
            self.download_requested = true;
            signals = self.signals();
        } else if !account_wants_files {
            // A fresh sign-in/offline choice will start its own download when it lands.
            self.download_requested = false;
        }

        // Already downloaded resources, missing prepared ones: start horizon-prepare once.
        if matches!(&signals.files, FilesSignal::Ready)
            && !resources_ready(&self.resources_root)
            && matches!(&signals.preparer, PrepareSignal::Idle)
            && !self.prepare_started
        {
            self.backend.start_preparer(&self.resources_root);
            self.prepare_started = true;
            signals = self.signals();
        }
        if !matches!(&signals.files, FilesSignal::Ready)
            && matches!(&signals.preparer, PrepareSignal::Idle)
        {
            self.prepare_started = false;
        }

        // Stage::Done + usable resources: clear the done marker and continue to the loader.
        if matches!(&signals.preparer, PrepareSignal::Done) && resources_ready(&self.resources_root)
        {
            self.clear_preparer_if_done();
            self.phase = SetupPhase::Ready;
            self.sign_in_detail = None;
            return self.phase.clone();
        }

        self.sign_in_detail = match &signals.account {
            AccountSignal::Resuming => Some(tr_or(
                "horizon.account.restoring",
                "Restoring the selected profile…",
            )),
            AccountSignal::Starting => Some(tr_or(
                "horizon.account.requesting_code",
                "Requesting a Microsoft sign-in code…",
            )),
            AccountSignal::Progress(label) => Some(label.clone()),
            _ => None,
        };
        let import = self.next_import();
        let mut phase = fold_phase(
            &signals,
            FoldContext {
                resources_ready: false,
                offline_prompt: self.offline_prompt,
                cancelled: self.cancelled,
            },
            import.as_ref(),
        );
        if let Some(failure) = &self.local_failure
            && matches!(
                &phase,
                SetupPhase::NeedSignIn | SetupPhase::ImportAvailable { .. }
            )
        {
            phase = SetupPhase::Failed {
                message: failure.clone(),
            };
        }
        self.phase = phase;
        self.phase.clone()
    }

    fn refresh_phase_only(&mut self) {
        if resources_ready(&self.resources_root) {
            self.phase = SetupPhase::Ready;
            self.sign_in_detail = None;
            return;
        }
        let signals = self.signals();
        self.sign_in_detail = match &signals.account {
            AccountSignal::Resuming => Some(tr_or(
                "horizon.account.restoring",
                "Restoring the selected profile…",
            )),
            AccountSignal::Starting => Some(tr_or(
                "horizon.account.requesting_code",
                "Requesting a Microsoft sign-in code…",
            )),
            AccountSignal::Progress(label) => Some(label.clone()),
            _ => None,
        };
        let import = self.next_import();
        let mut phase = fold_phase(
            &signals,
            FoldContext {
                resources_ready: false,
                offline_prompt: self.offline_prompt,
                cancelled: self.cancelled,
            },
            import.as_ref(),
        );
        if let Some(failure) = &self.local_failure
            && matches!(
                &phase,
                SetupPhase::NeedSignIn | SetupPhase::ImportAvailable { .. }
            )
        {
            phase = SetupPhase::Failed {
                message: failure.clone(),
            };
        }
        self.phase = phase;
    }

    fn refresh_inbox_if_due(&mut self) {
        let due = self
            .last_inbox_scan
            .is_none_or(|at| at.elapsed() >= INBOX_SCAN_INTERVAL);
        if due {
            let _ = self.scan_inbox();
        }
    }

    fn next_import(&self) -> Option<ImportCandidate> {
        let mut visible = self
            .candidates
            .iter()
            .filter(|candidate| !self.ignored_imports.contains(&candidate.path));
        let first = visible.next()?.clone();
        let remaining = visible.count();
        Some(ImportCandidate { remaining, ..first })
    }

    /// Scan the configured inbox folders for complete `.zip` packages. No
    /// network access happens here; `.part` files and folders are ignored. Returns the found
    /// paths sorted and records them for [`SetupPhase::ImportAvailable`].
    pub fn scan_inbox(&mut self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for dir in &self.inbox_dirs {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut entries: Vec<_> = entries.flatten().collect();
            entries.sort_by_key(|entry| entry.file_name());
            for entry in entries {
                if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".part") || name.starts_with('.') {
                    continue;
                }
                let ext = entry
                    .path()
                    .extension()
                    .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if !matches!(ext.as_str(), "zip" | "hshader" | "hmod") {
                    continue;
                }
                let path = entry.path();
                if seen.insert(path.clone()) {
                    found.push(path);
                }
            }
        }
        found.sort();
        let mut candidates = Vec::with_capacity(found.len());
        for path in &found {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (kind, _) = self.backend.classify(path);
            candidates.push(ImportCandidate {
                path: path.clone(),
                name,
                kind,
                remaining: 0,
            });
        }
        self.candidates = candidates;
        self.last_inbox_scan = Some(Instant::now());
        found
    }

    /// Start the Microsoft device-code sign-in (`accounts::sign_in` today; Horizon OAuth in
    /// F2).
    pub fn start_sign_in(&mut self) {
        if resources_ready(&self.resources_root) {
            self.clear_preparer_if_done();
            self.phase = SetupPhase::Ready;
            return;
        }
        self.cancelled = false;
        self.offline_prompt = false;
        self.local_failure = None;
        self.last_import_failed = None;
        self.download_requested = false;
        self.backend.sign_in();
        self.refresh_phase_only();
    }

    /// Cancel the sign-in or official-files download in progress. Keeps the player on the
    /// start screen instead of immediately restarting the download.
    pub fn cancel(&mut self) {
        if resources_ready(&self.resources_root) {
            return;
        }
        let phase = self.phase.clone();
        let signals = self.signals();
        match phase {
            SetupPhase::SigningIn | SetupPhase::DeviceCode { .. } => {
                self.backend.cancel_sign_in();
                self.cancelled = true;
                self.download_requested = false;
            }
            SetupPhase::Downloading { .. } => {
                if matches!(
                    &signals.files,
                    FilesSignal::Checking | FilesSignal::Downloading { .. }
                ) {
                    self.backend.cancel_download();
                }
                self.cancelled = true;
                self.download_requested = false;
            }
            SetupPhase::Offline => {
                self.offline_prompt = false;
            }
            _ => {
                if matches!(
                    &signals.account,
                    AccountSignal::Starting
                        | AccountSignal::Progress(_)
                        | AccountSignal::Code { .. }
                        | AccountSignal::Resuming
                ) {
                    self.backend.cancel_sign_in();
                    self.cancelled = true;
                    self.download_requested = false;
                } else if matches!(
                    &signals.files,
                    FilesSignal::Checking | FilesSignal::Downloading { .. }
                ) {
                    self.backend.cancel_download();
                    self.cancelled = true;
                    self.download_requested = false;
                }
            }
        }
        self.offline_prompt = false;
        self.local_failure = None;
        self.last_import_failed = None;
        self.refresh_phase_only();
    }

    /// Choose the offline option (`accounts::add_offline` today): creates/selects the offline
    /// profile, after which `poll` starts the official-files download once.
    pub fn start_offline(&mut self, name: impl Into<String>) {
        if resources_ready(&self.resources_root) {
            self.clear_preparer_if_done();
            self.phase = SetupPhase::Ready;
            return;
        }
        let name = name.into();
        if !crate::offline_name::is_valid_choice(&name) {
            let message = tr_or(
                "horizon.account.error.name_error",
                "Use 1–16 letters, numbers or underscores.",
            );
            self.local_failure = Some(message.clone());
            self.phase = SetupPhase::Failed { message };
            return;
        }
        self.cancelled = false;
        self.offline_prompt = false;
        self.local_failure = None;
        self.last_import_failed = None;
        self.download_requested = false;
        self.backend.add_offline(&name);
        self.refresh_phase_only();
    }

    /// Retry the step that failed (preparer, official files, sign-in or the last import).
    pub fn retry(&mut self) {
        self.cancelled = false;
        self.offline_prompt = false;
        if let Some(path) = self.last_import_failed.take() {
            let _ = self.import_package(path);
            return;
        }
        if self.local_failure.take().is_some() {
            self.refresh_phase_only();
            return;
        }
        if resources_ready(&self.resources_root) {
            self.clear_preparer_if_done();
            self.phase = SetupPhase::Ready;
            return;
        }
        let signals = self.signals();
        if matches!(
            &signals.preparer,
            PrepareSignal::Java { .. } | PrepareSignal::Unpacking | PrepareSignal::Preparing(_)
        ) || matches!(
            &signals.files,
            FilesSignal::Checking | FilesSignal::Downloading { .. }
        ) {
            self.refresh_phase_only();
            return;
        }
        match (&signals.preparer, &signals.files) {
            (
                PrepareSignal::Failed(_) | PrepareSignal::Done | PrepareSignal::Idle,
                FilesSignal::Ready,
            ) => {
                self.prepare_started = true;
                self.backend.start_preparer(&self.resources_root);
            }
            (_, FilesSignal::Failed(_)) => {
                self.download_requested = true;
                self.backend.download_files();
            }
            _ => match &signals.account {
                AccountSignal::Failed(_) => {
                    self.start_sign_in();
                    return;
                }
                AccountSignal::SignedIn(_) | AccountSignal::OfflineProfile(_)
                    if matches!(&signals.files, FilesSignal::Missing) =>
                {
                    self.download_requested = true;
                    self.backend.download_files();
                }
                _ => {
                    self.start_sign_in();
                    return;
                }
            },
        }
        self.refresh_phase_only();
    }

    /// Import one package: `Kind::Resources` is installed into `resources_root` and makes the
    /// setup [`SetupPhase::Ready`]; resource packs, worlds, mods, etc. land at their game
    /// destinations. Files inside an inbox folder are removed once successfully installed.
    pub fn import_package(&mut self, path: impl AsRef<Path>) -> Result<import::Installed, String> {
        let path = path.as_ref().to_path_buf();
        self.local_failure = None;
        self.last_import_failed = None;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "package".to_owned());
        let _ = self.backend.classify(&path);
        let places = self.backend.places(&self.resources_root);
        match self.backend.install(&path, &name, &places) {
            Ok(installed) => {
                log::info!("VR setup: import: {}", installed.message);
                self.notice = Some(installed.message.clone());
                self.ignored_imports.push(path.clone());
                self.candidates.retain(|candidate| candidate.path != path);
                if self
                    .inbox_dirs
                    .iter()
                    .any(|dir| path.parent() == Some(dir.as_path()))
                {
                    let _ = std::fs::remove_file(&path);
                }
                match installed.kind {
                    Kind::Resources => {
                        if resources_ready(&self.resources_root) {
                            self.clear_preparer_if_done();
                            self.phase = SetupPhase::Ready;
                        } else {
                            let message =
                                "The imported resources are missing or damaged.".to_owned();
                            self.local_failure = Some(message.clone());
                            self.phase = SetupPhase::Failed { message };
                        }
                    }
                    _ => {
                        self.offline_prompt = false;
                        self.refresh_phase_only();
                    }
                }
                Ok(installed)
            }
            Err(message) => {
                log::warn!("VR setup: import failed: {message}");
                self.local_failure = Some(message.clone());
                self.last_import_failed = Some(path.clone());
                self.ignored_imports.push(path.clone());
                self.candidates.retain(|candidate| candidate.path != path);
                self.phase = SetupPhase::Failed {
                    message: message.clone(),
                };
                Err(message)
            }
        }
    }

    /// Clear the preparer's `Done` marker once the prepared resources are usable, so a later
    /// start does not think preparation is still pending. Returns whether it cleared.
    pub fn clear_preparer_if_done(&mut self) -> bool {
        if matches!(self.backend.preparer(), PrepareSignal::Done)
            && resources_ready(&self.resources_root)
        {
            self.backend.clear_preparer();
            self.prepare_started = false;
            true
        } else {
            false
        }
    }

    /// Release the official downloaded files (`accounts::drop_files` via
    /// `preparer::drop_downloads`). Call this **after** the resource loader and game have
    /// loaded the prepared resources, never before: the loader still reads them. No-op unless
    /// the resources are ready and it has not already run.
    pub fn drop_downloads(&mut self) {
        if self.downloads_released || !resources_ready(&self.resources_root) {
            return;
        }
        self.downloads_released = true;
        self.backend.drop_downloads(&self.resources_root);
    }

    /// Apply one menu action from the controller or a future spatial UI button.
    pub fn apply_action(&mut self, action: Action) {
        match action {
            Action::Confirm => match self.phase.clone() {
                SetupPhase::NeedSignIn => self.start_sign_in(),
                SetupPhase::Offline => {
                    let name = self.offline_name.clone();
                    self.start_offline(name);
                }
                SetupPhase::ImportAvailable { path, .. } => {
                    let _ = self.import_package(path);
                }
                SetupPhase::Failed { .. } => self.retry(),
                SetupPhase::Ready
                | SetupPhase::SigningIn
                | SetupPhase::DeviceCode { .. }
                | SetupPhase::Downloading { .. }
                | SetupPhase::Preparing { .. } => {}
            },
            Action::Back => match self.phase.clone() {
                SetupPhase::SigningIn
                | SetupPhase::DeviceCode { .. }
                | SetupPhase::Downloading { .. } => self.cancel(),
                SetupPhase::Offline => {
                    self.offline_prompt = false;
                    self.refresh_phase_only();
                }
                SetupPhase::ImportAvailable { path, .. } => {
                    self.ignored_imports.push(path);
                    self.refresh_phase_only();
                }
                SetupPhase::Failed { .. } => {
                    if self.local_failure.take().is_some() {
                        self.last_import_failed = None;
                        self.refresh_phase_only();
                    }
                }
                SetupPhase::Ready | SetupPhase::NeedSignIn | SetupPhase::Preparing { .. } => {}
            },
            Action::Offline => {
                if matches!(
                    &self.phase,
                    SetupPhase::NeedSignIn
                        | SetupPhase::ImportAvailable { .. }
                        | SetupPhase::Failed { .. }
                        | SetupPhase::Offline
                ) {
                    self.local_failure = None;
                    self.last_import_failed = None;
                    self.offline_prompt = true;
                    self.refresh_phase_only();
                }
            }
            Action::Retry => {
                if matches!(&self.phase, SetupPhase::Failed { .. }) {
                    self.retry();
                }
            }
            Action::Import => {
                if let SetupPhase::ImportAvailable { path, .. } = self.phase.clone() {
                    let _ = self.import_package(path);
                } else {
                    if self.candidates.is_empty() {
                        let _ = self.scan_inbox();
                    }
                    if let Some(candidate) = self.next_import() {
                        let _ = self.import_package(candidate.path);
                    }
                }
            }
        }
    }

    /// Build the textual presentation for `boot_frame` (`ui_theme::draw_boot`).
    pub fn text(&self) -> SetupText {
        let title = tr_or("horizon.vr_setup.title", "VRustCraft VR setup");
        match &self.phase {
            SetupPhase::Ready => SetupText {
                title,
                status: tr_or("horizon.vr_setup.ready", "The game files are ready."),
                detail: None,
                code: None,
                link: None,
                progress: None,
                actions: Vec::new(),
                hint: tr_or("horizon.vr_setup.ready_hint", "Starting the game…"),
                notice: self.notice.clone(),
            },
            SetupPhase::NeedSignIn => SetupText {
                title: tr_or("horizon.vr_setup.start_title", "Set up VRustCraft"),
                status: tr_or(
                    "horizon.account.setup.intro",
                    "Sign in with Microsoft to download the official game files, choose an \
                     offline profile, or import a package prepared on a computer.",
                ),
                detail: None,
                code: None,
                link: None,
                progress: None,
                actions: vec![
                    ActionHint {
                        action: Action::Confirm,
                        control: "A / RT".into(),
                        label: tr_or("horizon.account.setup.microsoft", "Microsoft"),
                    },
                    ActionHint {
                        action: Action::Offline,
                        control: "Left stick down".into(),
                        label: tr_or("horizon.account.setup.offline_title", "Play offline"),
                    },
                    ActionHint {
                        action: Action::Import,
                        control: "Right stick down".into(),
                        label: tr_or("horizon.account.setup.import", "Files from a computer"),
                    },
                ],
                hint: tr_or(
                    "horizon.vr_setup.hint_start",
                    "A / RT: sign in · Left stick down: play offline · Right stick down: import \
                     a package",
                ),
                notice: self.notice.clone(),
            },
            SetupPhase::Offline => SetupText {
                title: tr_or("horizon.vr_setup.offline_title", "Play offline"),
                status: tr_or(
                    "horizon.vr_setup.offline_confirm",
                    "Are you sure? You will not be able to play on most servers! We highly \
                     recommend signing in with Microsoft.",
                ),
                detail: Some(format!("Offline name: {}", self.offline_name)),
                code: None,
                link: None,
                progress: None,
                actions: vec![
                    ActionHint {
                        action: Action::Confirm,
                        control: "A / RT".into(),
                        label: tr_or("horizon.account.setup.offline_title", "Play offline"),
                    },
                    ActionHint {
                        action: Action::Back,
                        control: "B".into(),
                        label: tr_or("horizon.account.back", "Back"),
                    },
                ],
                hint: tr_or(
                    "horizon.vr_setup.hint_offline",
                    "A / RT: play offline · B: back",
                ),
                notice: self.notice.clone(),
            },
            SetupPhase::SigningIn => SetupText {
                title: tr_or("horizon.account.setup.microsoft", "Microsoft"),
                status: self
                    .sign_in_detail
                    .clone()
                    .unwrap_or_else(|| tr_or("horizon.account.working", "Signing in…")),
                detail: Some(tr_or(
                    "horizon.account.waiting_browser",
                    "Waiting for you to finish in the browser.",
                )),
                code: None,
                link: None,
                progress: None,
                actions: vec![ActionHint {
                    action: Action::Back,
                    control: "B".into(),
                    label: tr_or("horizon.account.cancel", "Cancel"),
                }],
                hint: tr_or("horizon.vr_setup.hint_cancel_signin", "B: cancel sign-in"),
                notice: self.notice.clone(),
            },
            SetupPhase::DeviceCode { code, link } => SetupText {
                title: tr_or("horizon.account.setup.microsoft", "Microsoft"),
                status: tr_or(
                    "horizon.account.device_code",
                    "Open the link and enter this code:",
                ),
                detail: Some(tr_or(
                    "horizon.account.waiting_browser",
                    "Waiting for you to finish in the browser. Horizon checks automatically.",
                )),
                code: Some(code.clone()),
                link: Some(link.clone()),
                progress: None,
                actions: vec![
                    ActionHint {
                        action: Action::Confirm,
                        control: "A / RT".into(),
                        label: tr_or("horizon.vr_setup.open_link_action", "Open link"),
                    },
                    ActionHint {
                        action: Action::Back,
                        control: "B".into(),
                        label: tr_or("horizon.account.cancel", "Cancel"),
                    },
                ],
                hint: tr_or(
                    "horizon.vr_setup.hint_device_code",
                    "A / RT: open the link in the browser · B: cancel sign-in · the game continues automatically when you finish",
                ),
                notice: self.notice.clone(),
            },
            SetupPhase::Downloading { label, progress } => SetupText {
                title: tr_or("horizon.vr_setup.downloading_title", "Downloading the game"),
                status: label.clone(),
                detail: Some(tr_or(
                    "horizon.vr_setup.downloading_detail",
                    "From Mojang's servers, checked file by file.",
                )),
                code: None,
                link: None,
                progress: Some(*progress),
                actions: vec![ActionHint {
                    action: Action::Back,
                    control: "B".into(),
                    label: tr_or("horizon.account.cancel", "Cancel"),
                }],
                hint: tr_or(
                    "horizon.vr_setup.hint_cancel_download",
                    "B: cancel download",
                ),
                notice: self.notice.clone(),
            },
            SetupPhase::Preparing { line } => SetupText {
                title: tr_or("horizon.vr_setup.preparing_title", "Preparing the game"),
                status: tr_or(
                    "horizon.account.setup.preparing",
                    "Preparing the game files…",
                ),
                detail: Some(line.clone()),
                code: None,
                link: None,
                progress: None,
                actions: Vec::new(),
                hint: tr_or(
                    "horizon.vr_setup.hint_preparing",
                    "This takes a few minutes. Keep the headset on.",
                ),
                notice: self.notice.clone(),
            },
            SetupPhase::ImportAvailable {
                path,
                name,
                kind,
                remaining,
            } => SetupText {
                title: tr_or("horizon.vr_setup.import_title", "Import a file"),
                status: format!(
                    "{} {name}",
                    tr_or(
                        "horizon.vr_setup.import_found",
                        "Found in the import inbox:"
                    )
                ),
                detail: Some(format!(
                    "{} · {}{}",
                    kind_label(*kind),
                    path.display(),
                    if *remaining > 0 {
                        format!(" · and {remaining} more")
                    } else {
                        String::new()
                    }
                )),
                code: None,
                link: None,
                progress: None,
                actions: vec![
                    ActionHint {
                        action: Action::Confirm,
                        control: "A / RT".into(),
                        label: tr_or("horizon.vr_setup.import_action", "Import"),
                    },
                    ActionHint {
                        action: Action::Back,
                        control: "B".into(),
                        label: tr_or("horizon.vr_setup.import_later", "Not now"),
                    },
                    ActionHint {
                        action: Action::Offline,
                        control: "Left stick down".into(),
                        label: tr_or("horizon.account.setup.offline_title", "Play offline"),
                    },
                    ActionHint {
                        action: Action::Import,
                        control: "Right stick down".into(),
                        label: tr_or("horizon.account.setup.import", "Files from a computer"),
                    },
                ],
                hint: tr_or(
                    "horizon.vr_setup.hint_import",
                    "A / RT: import this file · B: not now · Left stick down: play offline · \
                     Right stick down: next package",
                ),
                notice: self.notice.clone(),
            },
            SetupPhase::Failed { message } => SetupText {
                title: tr_or("horizon.vr_setup.failed_title", "Something went wrong"),
                status: display_error(message),
                detail: self
                    .last_import_failed
                    .as_ref()
                    .map(|path| format!("Import: {}", path.display())),
                code: None,
                link: None,
                progress: None,
                actions: vec![
                    ActionHint {
                        action: Action::Retry,
                        control: "A / RT".into(),
                        label: tr_or("horizon.vr_setup.retry", "Try again"),
                    },
                    ActionHint {
                        action: Action::Offline,
                        control: "Left stick down".into(),
                        label: tr_or("horizon.account.setup.offline_title", "Play offline"),
                    },
                    ActionHint {
                        action: Action::Import,
                        control: "Right stick down".into(),
                        label: tr_or("horizon.account.setup.import", "Files from a computer"),
                    },
                ],
                hint: tr_or(
                    "horizon.vr_setup.hint_failed",
                    "A / RT / Y: try again · Left stick down: play offline · Right stick down: \
                     import a package",
                ),
                notice: self.notice.clone(),
            },
        }
    }

    /// Lines for `ui_theme::draw_boot` / the `boot_frame` stereo helper in
    /// `game/runtime/vr.rs` while this setup is up.
    pub fn status_lines(&self) -> Vec<String> {
        self.text().lines()
    }
}

fn kind_label(kind: Kind) -> String {
    match kind {
        Kind::ResourcePack => tr_or("horizon.vr_setup.kind_resource_pack", "Resource pack"),
        Kind::DataPack => tr_or("horizon.vr_setup.kind_data_pack", "Data pack"),
        Kind::ShaderPack => tr_or("horizon.vr_setup.kind_shader_pack", "Shader pack"),
        Kind::World => tr_or("horizon.vr_setup.kind_world", "World"),
        Kind::Mod => tr_or("horizon.vr_setup.kind_mod", "Mod"),
        Kind::NativeMod => tr_or("horizon.vr_setup.kind_native_mod", "Native mod"),
        Kind::GpuDriver => tr_or("horizon.vr_setup.kind_gpu_driver", "GPU driver"),
        Kind::Resources => tr_or("horizon.vr_setup.kind_resources", "Prepared resources"),
        Kind::Bedrock => tr_or("horizon.vr_setup.kind_bedrock", "Bedrock content"),
        Kind::Skin => tr_or("horizon.vr_setup.kind_skin", "Skin"),
        Kind::Unknown => tr_or("horizon.vr_setup.kind_unknown", "Unknown file"),
    }
}

fn tr_or(key: &str, fallback: &str) -> String {
    crate::lang::get_or(key, fallback)
}

/// One action available on the current screen, with its controller hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionHint {
    pub action: Action,
    pub control: String,
    pub label: String,
}

/// Textual presentation of the setup for `boot_frame` / `ui_theme::draw_boot`.
#[derive(Clone, Debug, PartialEq)]
pub struct SetupText {
    pub title: String,
    pub status: String,
    pub detail: Option<String>,
    /// Device code, shown large/verbatim.
    pub code: Option<String>,
    /// Verification link for the device code.
    pub link: Option<String>,
    /// Download fraction `0.0..=1.0`, rendered as a bar and percentage.
    pub progress: Option<f32>,
    pub actions: Vec<ActionHint>,
    /// Controller legend/hint line.
    pub hint: String,
    pub notice: Option<String>,
}

impl SetupText {
    /// Flatten into the lines passed to `ui_theme::draw_boot` / `boot_frame`.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        lines.push(self.title.clone());
        lines.push(self.status.clone());
        if let Some(detail) = &self.detail {
            lines.push(detail.clone());
        }
        if let Some(code) = &self.code {
            lines.push(format!(
                "{} {code}",
                tr_or("horizon.vr_setup.code", "Code:")
            ));
        }
        if let Some(link) = &self.link {
            lines.push(format!(
                "{} {link}",
                tr_or("horizon.vr_setup.open_link", "Link:")
            ));
        }
        if let Some(progress) = self.progress {
            lines.push(format_progress(progress));
        }
        if !self.actions.is_empty() {
            let actions = self
                .actions
                .iter()
                .map(|hint| format!("{}: {}", hint.control, hint.label))
                .collect::<Vec<_>>()
                .join(" | ");
            lines.push(actions);
        }
        if !self.hint.is_empty() {
            lines.push(self.hint.clone());
        }
        if let Some(notice) = &self.notice {
            lines.push(notice.clone());
        }
        lines
    }
}

fn format_progress(progress: f32) -> String {
    let clamped = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let filled = (clamped * 10.0).round() as usize;
    let bar = format!("[{}{}]", "#".repeat(filled), "-".repeat(10 - filled));
    format!("{bar} {:.0}%", clamped * 100.0)
}

/// Menu actions the VR setup understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A / right trigger: primary action (sign in, confirm offline, import, retry).
    Confirm,
    /// B: cancel sign-in/download, back from offline, dismiss an import offer.
    Back,
    /// Left stick down: choose the offline option.
    Offline,
    /// Y: retry after a failure.
    Retry,
    /// Right stick down: import the next inbox package (scans first if needed).
    Import,
}

fn trigger_pressed(frame: &VrInputFrame, hand: VrHand) -> bool {
    frame.trigger(hand) >= TRIGGER_CONFIRM_THRESHOLD || frame.is_pressed(hand, VrButton::Trigger)
}

fn stick_down(frame: &VrInputFrame, hand: VrHand) -> bool {
    let stick = match hand {
        VrHand::Left => frame.left_stick,
        VrHand::Right => frame.right_stick,
    };
    stick[0].is_finite() && stick[1].is_finite() && stick[1] <= -STICK_DOWN_THRESHOLD
}

/// Edge-detect one setup [`Action`] from consecutive raw controller frames.
///
/// * A (right hand) or right trigger crossing [`TRIGGER_CONFIRM_THRESHOLD`] -> [`Action::Confirm`]
/// * B (right hand) -> [`Action::Back`]
/// * Y (either hand) -> [`Action::Retry`]
/// * left stick pushed down past [`STICK_DOWN_THRESHOLD`] -> [`Action::Offline`]
/// * right stick pushed down past [`STICK_DOWN_THRESHOLD`] -> [`Action::Import`]
pub fn action_from_frames(previous: &VrInputFrame, current: &VrInputFrame) -> Option<Action> {
    let pressed = |hand: VrHand, button: VrButton| {
        current.is_pressed(hand, button) && !previous.is_pressed(hand, button)
    };
    if pressed(VrHand::Right, VrButton::A)
        || (trigger_pressed(current, VrHand::Right) && !trigger_pressed(previous, VrHand::Right))
    {
        return Some(Action::Confirm);
    }
    if pressed(VrHand::Right, VrButton::B) {
        return Some(Action::Back);
    }
    if pressed(VrHand::Left, VrButton::Y) || pressed(VrHand::Right, VrButton::Y) {
        return Some(Action::Retry);
    }
    if stick_down(current, VrHand::Left) && !stick_down(previous, VrHand::Left) {
        return Some(Action::Offline);
    }
    if stick_down(current, VrHand::Right) && !stick_down(previous, VrHand::Right) {
        return Some(Action::Import);
    }
    None
}

/// Like [`action_from_frames`], but also accepts buttons remapped through
/// [`VrInputState`] (a trigger mapped to `Attack`/`Use` confirms and `Back` cancels). Physical
/// A/B keep their menu roles regardless of the gameplay mapping.
pub fn action_from_input_state(
    state: &VrInputState,
    previous: &VrInputFrame,
    current: &VrInputFrame,
) -> Option<Action> {
    use horizon_xr::GameAction;
    if let Some(action) = action_from_frames(previous, current) {
        return Some(action);
    }
    if state.just_pressed(GameAction::Use) || state.just_pressed(GameAction::Attack) {
        return Some(Action::Confirm);
    }
    if state.just_pressed(GameAction::Back) {
        return Some(Action::Back);
    }
    None
}

/// Map the non-gameplay confirm/back taps produced by `VrControlState` to setup actions.
pub fn action_from_control_output(output: &VrControlOutput) -> Option<Action> {
    if output.taps & TAP_CONFIRM != 0 {
        Some(Action::Confirm)
    } else if output.taps & TAP_BACK != 0 {
        Some(Action::Back)
    } else {
        None
    }
}

/// Per-frame setup input helper: owns the [`VrInputState`] and previous frame, yielding at
/// most one edge-triggered [`Action`] per frame.
#[derive(Clone, Debug, Default)]
pub struct VrSetupInput {
    state: VrInputState,
    previous: VrInputFrame,
}

impl VrSetupInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one frame and return the setup action it produced, if any.
    pub fn update(&mut self, config: &InputConfig, frame: VrInputFrame) -> Option<Action> {
        self.state.update(config, frame.clone());
        let action = action_from_input_state(&self.state, &self.previous, &frame);
        self.previous = frame;
        action
    }

    pub fn reset(&mut self) {
        self.state.reset();
        self.previous = VrInputFrame::default();
    }

    pub fn input_state(&self) -> &VrInputState {
        &self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[derive(Default)]
    struct MockBackend {
        account: AccountSignal,
        files: FilesSignal,
        preparer: PrepareSignal,
        calls: Vec<String>,
        offline_names: Vec<String>,
        game_root: PathBuf,
        start_preparer_result: Option<PrepareSignal>,
    }

    impl MockBackend {
        fn new(_install_root: &Path, game_root: &Path) -> Self {
            Self {
                game_root: game_root.to_path_buf(),
                ..Self::default()
            }
        }

        fn called(&self, call: &str) -> usize {
            self.calls.iter().filter(|entry| *entry == call).count()
        }
    }

    impl SetupBackend for MockBackend {
        fn account(&self) -> AccountSignal {
            self.account.clone()
        }

        fn files(&self) -> FilesSignal {
            self.files.clone()
        }

        fn preparer(&self) -> PrepareSignal {
            self.preparer.clone()
        }

        fn sign_in(&mut self) {
            self.calls.push("sign_in".into());
            self.account = AccountSignal::Starting;
        }

        fn cancel_sign_in(&mut self) {
            self.calls.push("cancel_sign_in".into());
            self.account = AccountSignal::Offline;
        }

        fn cancel_download(&mut self) {
            self.calls.push("cancel_download".into());
        }

        fn add_offline(&mut self, name: &str) {
            self.calls.push("add_offline".into());
            self.offline_names.push(name.to_owned());
            self.account = AccountSignal::OfflineProfile(name.to_owned());
        }

        fn download_files(&mut self) {
            self.calls.push("download_files".into());
            self.files = FilesSignal::Checking;
        }

        fn start_preparer(&mut self, _resources: &Path) {
            self.calls.push("start_preparer".into());
            self.preparer = self
                .start_preparer_result
                .take()
                .unwrap_or_else(|| PrepareSignal::Preparing("Preparing".into()));
        }

        fn clear_preparer(&mut self) {
            self.calls.push("clear_preparer".into());
            self.preparer = PrepareSignal::Idle;
        }

        fn drop_downloads(&mut self, _resources: &Path) {
            self.calls.push("drop_downloads".into());
        }

        fn classify(&self, path: &Path) -> (Kind, String) {
            import::classify(path)
        }

        fn places(&self, resources: &Path) -> Places {
            Places {
                game: self.game_root.clone(),
                resources: resources.to_path_buf(),
            }
        }

        fn install(
            &mut self,
            path: &Path,
            name: &str,
            places: &Places,
        ) -> Result<import::Installed, String> {
            import::install(path, name, places)
        }
    }

    fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    fn resources_zip(dir: &Path, name: &str) -> PathBuf {
        let manifest = format!(r#"{{"data_version": {}}}"#, horizon_world::DATA_VERSION);
        let path = dir.join(name);
        write_zip(
            &path,
            &[
                ("horizon-resources.json", manifest.as_bytes()),
                ("facts.json", b"[]"),
            ],
        );
        path
    }

    fn ready_resources(root: &Path) {
        fs::create_dir_all(root).unwrap();
        fs::write(
            root.join("horizon-resources.json"),
            format!(r#"{{"data_version": {}}}"#, horizon_world::DATA_VERSION),
        )
        .unwrap();
    }

    fn setup_with(backend: MockBackend, root: &Path) -> VrSetup<MockBackend> {
        VrSetup::with_backend(backend, root.to_path_buf(), Vec::new())
    }

    #[test]
    fn resources_ready_rejects_missing_empty_corrupt_and_damaged_manifests() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(!resources_ready(root), "missing manifest");

        fs::write(root.join("horizon-resources.json"), b"").unwrap();
        assert!(!resources_ready(root), "empty manifest");
        fs::write(root.join("horizon-resources.json"), b" \n\t").unwrap();
        assert!(!resources_ready(root), "whitespace manifest");
        fs::write(root.join("horizon-resources.json"), b"{not json").unwrap();
        assert!(!resources_ready(root), "corrupt manifest");

        fs::write(root.join("horizon-resources.json"), b"{}").unwrap();
        assert!(resources_ready(root));
        // A partial preparation left an empty top-level json: what the loader also calls
        // damaged.
        fs::write(root.join("facts.json"), b"").unwrap();
        assert!(!resources_ready(root), "empty companion json");
        fs::write(root.join("facts.json"), b"[]").unwrap();
        assert!(resources_ready(root));
        fs::remove_file(root.join("horizon-resources.json")).unwrap();
        assert!(!resources_ready(root));
    }

    #[test]
    fn fold_phase_orders_preparer_files_account_and_import_like_the_touch_setup() {
        let mut signals = SetupSignals::default();
        let ctx = FoldContext::default();
        assert_eq!(fold_phase(&signals, ctx, None), SetupPhase::NeedSignIn);

        // Offline prompt interrupts the start screen.
        assert_eq!(
            fold_phase(
                &signals,
                FoldContext {
                    offline_prompt: true,
                    ..ctx
                },
                None
            ),
            SetupPhase::Offline
        );

        // Device code <-> signed in transitions.
        signals.account = AccountSignal::Code {
            code: "ABCD-1234".into(),
            link: "https://www.microsoft.com/link".into(),
        };
        assert_eq!(
            fold_phase(&signals, ctx, None),
            SetupPhase::DeviceCode {
                code: "ABCD-1234".into(),
                link: "https://www.microsoft.com/link".into(),
            }
        );
        signals.account = AccountSignal::Starting;
        assert_eq!(fold_phase(&signals, ctx, None), SetupPhase::SigningIn);
        signals.account = AccountSignal::Resuming;
        assert_eq!(fold_phase(&signals, ctx, None), SetupPhase::SigningIn);
        signals.account = AccountSignal::Progress("Checking Xbox".into());
        assert_eq!(fold_phase(&signals, ctx, None), SetupPhase::SigningIn);
        signals.account = AccountSignal::Failed("sign-in failed".into());
        assert_eq!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Failed {
                message: "sign-in failed".into()
            }
        );

        signals.account = AccountSignal::SignedIn("Alex".into());
        assert!(matches!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Downloading { .. }
        ));
        assert_eq!(
            fold_phase(
                &signals,
                FoldContext {
                    cancelled: true,
                    ..ctx
                },
                None
            ),
            SetupPhase::NeedSignIn
        );

        // Files checking / downloading / failed / ready.
        signals.files = FilesSignal::Checking;
        assert!(matches!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Downloading { progress, .. } if progress == 0.0
        ));
        signals.files = FilesSignal::Downloading {
            files: 50,
            files_total: 100,
            bytes: 250,
            bytes_total: 1000,
        };
        match fold_phase(&signals, ctx, None) {
            SetupPhase::Downloading { label, progress } => {
                assert!((progress - 0.25).abs() < 1e-5);
                assert!(label.contains("50 of 100 files"), "{label}");
                assert!(label.contains("MB"), "{label}");
            }
            other => panic!("expected Downloading, got {other:?}"),
        }
        signals.files = FilesSignal::Failed("network down".into());
        assert_eq!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Failed {
                message: "network down".into()
            }
        );
        signals.files = FilesSignal::Ready;
        assert!(matches!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Preparing { .. }
        ));

        // Preparer stages: Java -> Preparing -> Done, then Ready only with usable resources.
        signals.preparer = PrepareSignal::Java {
            done: 5_000_000,
            total: 10_000_000,
        };
        match fold_phase(&signals, ctx, None) {
            SetupPhase::Preparing { line } => assert!(line.contains("50%"), "{line}"),
            other => panic!("expected Preparing, got {other:?}"),
        }
        signals.preparer = PrepareSignal::Unpacking;
        assert_eq!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Preparing {
                line: "Unpacking Java…".into()
            }
        );
        signals.preparer = PrepareSignal::Preparing("preparing terrain".into());
        assert_eq!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Preparing {
                line: "preparing terrain".into()
            }
        );
        signals.preparer = PrepareSignal::Done;
        assert!(matches!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Failed { .. }
        ));
        assert_eq!(
            fold_phase(
                &signals,
                FoldContext {
                    resources_ready: true,
                    ..ctx
                },
                None
            ),
            SetupPhase::Ready
        );
        signals.preparer = PrepareSignal::Failed("broken".into());
        assert_eq!(
            fold_phase(&signals, ctx, None),
            SetupPhase::Failed {
                message: "broken".into()
            }
        );

        // Import offer only when idle at the start screen.
        signals.preparer = PrepareSignal::Idle;
        signals.files = FilesSignal::Missing;
        signals.account = AccountSignal::Offline;
        let candidate = ImportCandidate {
            path: PathBuf::from("/tmp/pack.zip"),
            name: "pack.zip".into(),
            kind: Kind::Resources,
            remaining: 2,
        };
        assert_eq!(
            fold_phase(&signals, ctx, Some(&candidate)),
            SetupPhase::ImportAvailable {
                path: candidate.path.clone(),
                name: candidate.name.clone(),
                kind: Kind::Resources,
                remaining: 2,
            }
        );
        signals.account = AccountSignal::OfflineProfile("Local".into());
        assert_eq!(
            fold_phase(&signals, ctx, Some(&candidate)),
            SetupPhase::Downloading {
                label: "Starting the game files download…".into(),
                progress: 0.0,
            }
        );
    }

    #[test]
    fn poll_starts_download_once_then_preparer_once_then_becomes_ready() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        let game = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        let mut backend = MockBackend::new(&root, &game);
        backend.account = AccountSignal::SignedIn("Alex".into());
        let mut setup = setup_with(backend, &root);

        assert_eq!(
            setup.poll(),
            SetupPhase::Downloading {
                label: "Checking the game files…".into(),
                progress: 0.0,
            }
        );
        assert_eq!(setup.backend.called("download_files"), 1);
        let _ = setup.poll();
        assert_eq!(
            setup.backend.called("download_files"),
            1,
            "download starts once"
        );

        setup.backend.files = FilesSignal::Ready;
        assert!(matches!(setup.poll(), SetupPhase::Preparing { .. }));
        assert_eq!(setup.backend.called("start_preparer"), 1);
        let _ = setup.poll();
        assert_eq!(setup.backend.called("start_preparer"), 1);

        setup.backend.preparer = PrepareSignal::Preparing("preparing".into());
        assert_eq!(
            setup.poll(),
            SetupPhase::Preparing {
                line: "preparing".into()
            }
        );
        ready_resources(&root);
        setup.backend.preparer = PrepareSignal::Done;
        assert_eq!(setup.poll(), SetupPhase::Ready);
        assert_eq!(setup.backend.called("clear_preparer"), 1);
        assert_eq!(setup.backend.called("drop_downloads"), 0);
        assert_eq!(setup.poll(), SetupPhase::Ready);
        assert_eq!(setup.backend.called("clear_preparer"), 1);
        assert_eq!(setup.backend.called("drop_downloads"), 0);

        setup.drop_downloads();
        setup.drop_downloads();
        assert_eq!(setup.backend.called("drop_downloads"), 1);
    }

    #[test]
    fn offline_choice_creates_profile_and_auto_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        fs::create_dir_all(&root).unwrap();
        let backend = MockBackend::new(&root, &dir.path().join("game"));
        let mut setup = setup_with(backend, &root);
        assert_eq!(setup.poll(), SetupPhase::NeedSignIn);

        setup.apply_action(Action::Offline);
        assert_eq!(setup.phase(), &SetupPhase::Offline);
        setup.apply_action(Action::Back);
        assert_eq!(setup.phase(), &SetupPhase::NeedSignIn);
        setup.apply_action(Action::Offline);
        setup.apply_action(Action::Confirm);
        assert_eq!(
            setup.backend.offline_names,
            vec![DEFAULT_OFFLINE_NAME.to_owned()]
        );
        assert_eq!(
            setup.phase(),
            &SetupPhase::Downloading {
                label: "Starting the game files download…".into(),
                progress: 0.0,
            }
        );
        setup.poll();
        assert_eq!(setup.backend.called("download_files"), 1);
        assert_eq!(
            setup.phase(),
            &SetupPhase::Downloading {
                label: "Checking the game files…".into(),
                progress: 0.0,
            }
        );

        let mut named = setup_with(MockBackend::new(&root, &dir.path().join("game")), &root);
        named.start_offline("Local_1");
        assert_eq!(named.backend.offline_names, vec!["Local_1".to_owned()]);
        named.start_offline("bad name");
        assert!(matches!(named.phase(), SetupPhase::Failed { .. }));
    }

    #[test]
    fn sign_in_code_and_cancel_actions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        fs::create_dir_all(&root).unwrap();
        let backend = MockBackend::new(&root, &dir.path().join("game"));
        let mut setup = setup_with(backend, &root);

        setup.apply_action(Action::Confirm);
        assert_eq!(setup.backend.called("sign_in"), 1);
        assert_eq!(setup.phase(), &SetupPhase::SigningIn);

        setup.backend.account = AccountSignal::Code {
            code: "WXYZ-9876".into(),
            link: "https://www.microsoft.com/link".into(),
        };
        assert_eq!(
            setup.poll(),
            SetupPhase::DeviceCode {
                code: "WXYZ-9876".into(),
                link: "https://www.microsoft.com/link".into(),
            }
        );
        let lines = setup.status_lines();
        assert!(lines.iter().any(|line| line.contains("WXYZ-9876")));
        assert!(
            lines
                .iter()
                .any(|line| line.contains("https://www.microsoft.com/link"))
        );
        assert!(lines.iter().any(|line| line.contains("B")));

        setup.apply_action(Action::Back);
        assert_eq!(setup.backend.called("cancel_sign_in"), 1);
        assert_eq!(setup.phase(), &SetupPhase::NeedSignIn);
    }

    #[test]
    fn cancelling_download_suppresses_automatic_restart() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        fs::create_dir_all(&root).unwrap();
        let mut backend = MockBackend::new(&root, &dir.path().join("game"));
        backend.account = AccountSignal::SignedIn("Alex".into());
        backend.files = FilesSignal::Downloading {
            files: 1,
            files_total: 4,
            bytes: 10,
            bytes_total: 40,
        };
        let mut setup = setup_with(backend, &root);
        assert!(matches!(setup.poll(), SetupPhase::Downloading { .. }));
        assert_eq!(setup.backend.called("download_files"), 0);

        setup.apply_action(Action::Back);
        assert_eq!(setup.backend.called("cancel_download"), 1);
        setup.backend.files = FilesSignal::Missing;
        assert_eq!(setup.poll(), SetupPhase::NeedSignIn);
        assert_eq!(setup.backend.called("download_files"), 0);
        let _ = setup.poll();
        assert_eq!(setup.backend.called("download_files"), 0);
    }

    #[test]
    fn retry_repeats_the_failed_step() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        fs::create_dir_all(&root).unwrap();

        // Failed preparer (files Ready): retry starts the preparer again.
        let mut backend = MockBackend::new(&root, &dir.path().join("game"));
        backend.account = AccountSignal::SignedIn("Alex".into());
        backend.files = FilesSignal::Ready;
        backend.preparer = PrepareSignal::Failed("prepare broke".into());
        let mut setup = setup_with(backend, &root);
        assert_eq!(
            setup.poll(),
            SetupPhase::Failed {
                message: "prepare broke".into()
            }
        );
        setup.apply_action(Action::Retry);
        assert_eq!(setup.backend.called("start_preparer"), 1);
        assert!(matches!(setup.poll(), SetupPhase::Preparing { .. }));

        // Failed files: retry calls download_files.
        let mut backend = MockBackend::new(&root, &dir.path().join("game"));
        backend.account = AccountSignal::SignedIn("Alex".into());
        backend.files = FilesSignal::Failed("network".into());
        let mut setup = setup_with(backend, &root);
        assert!(matches!(setup.poll(), SetupPhase::Failed { .. }));
        setup.apply_action(Action::Retry);
        assert_eq!(setup.backend.called("download_files"), 1);
        assert!(matches!(setup.poll(), SetupPhase::Downloading { .. }));

        // Failed sign-in: retry signs in again.
        let mut backend = MockBackend::new(&root, &dir.path().join("game"));
        backend.account = AccountSignal::Failed("denied".into());
        let mut setup = setup_with(backend, &root);
        assert!(matches!(setup.poll(), SetupPhase::Failed { .. }));
        setup.apply_action(Action::Confirm);
        assert_eq!(setup.backend.called("sign_in"), 1);
        assert_eq!(setup.phase(), &SetupPhase::SigningIn);
    }

    #[test]
    fn scan_inbox_finds_only_complete_zip_packages() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        let inbox = dir.path().join("inbox");
        let game = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&inbox).unwrap();
        let pack = resources_zip(&inbox, "a.zip");
        let resource_pack = inbox.join("b.zip");
        write_zip(&resource_pack, &[("pack.mcmeta", b"{}")]);
        fs::write(inbox.join("notes.txt"), b"hi").unwrap();
        fs::write(inbox.join("partial.zip.part"), b"partial").unwrap();
        fs::create_dir_all(inbox.join("folder.zip")).unwrap();

        let backend = MockBackend::new(&root, &game);
        let mut setup = VrSetup::with_backend(
            backend,
            root.clone(),
            vec![inbox.clone(), inbox.join("missing")],
        );
        let found = setup.scan_inbox();
        let mut expected = vec![pack.clone(), resource_pack.clone()];
        expected.sort();
        assert_eq!(found, expected);
        assert_eq!(
            setup.poll(),
            SetupPhase::ImportAvailable {
                path: expected[0].clone(),
                name: expected[0]
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                kind: Kind::Resources,
                remaining: 1,
            }
        );
        setup.apply_action(Action::Back);
        assert_eq!(
            setup.phase(),
            &SetupPhase::ImportAvailable {
                path: expected[1].clone(),
                name: expected[1]
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                kind: Kind::ResourcePack,
                remaining: 0,
            }
        );
        setup.apply_action(Action::Back);
        assert_eq!(setup.phase(), &SetupPhase::NeedSignIn);
    }

    #[test]
    fn import_package_installs_resources_or_game_destinations() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        let inbox = dir.path().join("inbox");
        let game = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&inbox).unwrap();
        let backend = MockBackend::new(&root, &game);
        let mut setup = VrSetup::with_backend(backend, root.clone(), vec![inbox.clone()]);

        // Resource pack: lands in game/resourcepacks.
        let pack = inbox.join("Faithful.zip");
        write_zip(&pack, &[("pack.mcmeta", b"{}")]);
        let installed = setup.import_package(&pack).unwrap();
        assert_eq!(installed.kind, Kind::ResourcePack);
        assert!(game.join("resourcepacks/Faithful.zip").is_file());
        assert!(!pack.exists(), "installed inbox file is consumed");

        // World: lands in game/saves/<name>.
        let world = inbox.join("Castle.zip");
        write_zip(
            &world,
            &[("Castle/level.dat", b"L"), ("Castle/session.lock", b"")],
        );
        let installed = setup.import_package(&world).unwrap();
        assert_eq!(installed.kind, Kind::World);
        assert_eq!(fs::read(game.join("saves/Castle/level.dat")).unwrap(), b"L");
        assert!(!game.join("saves/Castle/session.lock").exists());

        // Prepared resources: installed into resources_root, then Ready.
        let resources = resources_zip(&inbox, "prepared.zip");
        let installed = setup.import_package(&resources).unwrap();
        assert_eq!(installed.kind, Kind::Resources);
        assert!(resources_ready(&root));
        assert_eq!(setup.phase(), &SetupPhase::Ready);
        assert!(!resources.exists());
    }

    #[test]
    fn import_failure_shows_failed_and_retries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        let inbox = dir.path().join("inbox");
        let game = dir.path().join("game");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&inbox).unwrap();
        let backend = MockBackend::new(&root, &game);
        let mut setup = VrSetup::with_backend(backend, root.clone(), vec![inbox.clone()]);
        let bad = inbox.join("bad.zip");
        write_zip(&bad, &[("readme.txt", b"nothing")]);
        let error = setup.import_package(&bad).unwrap_err();
        assert!(error.contains("does not know"), "{error}");
        assert!(matches!(setup.phase(), SetupPhase::Failed { .. }));
        // Failure stays visible on poll until the player acts.
        assert!(matches!(setup.poll(), SetupPhase::Failed { .. }));
        setup.apply_action(Action::Back);
        assert_eq!(setup.phase(), &SetupPhase::NeedSignIn);
    }

    #[test]
    fn action_mapping_uses_edges_for_buttons_triggers_and_sticks() {
        let neutral = VrInputFrame::default();
        let mut a = neutral.clone();
        a.set_pressed(VrHand::Right, VrButton::A, true);
        assert_eq!(action_from_frames(&neutral, &a), Some(Action::Confirm));
        assert_eq!(action_from_frames(&a, &a), None, "held A has no new edge");
        let mut released = neutral.clone();
        released.set_pressed(VrHand::Right, VrButton::A, true);
        let mut b = released.clone();
        b.set_pressed(VrHand::Right, VrButton::A, false);
        b.set_pressed(VrHand::Right, VrButton::B, true);
        assert_eq!(action_from_frames(&released, &b), Some(Action::Back));

        let trigger = VrInputFrame {
            right_trigger: 0.8,
            ..neutral.clone()
        };
        assert_eq!(
            action_from_frames(&neutral, &trigger),
            Some(Action::Confirm)
        );
        assert_eq!(action_from_frames(&trigger, &trigger), None);

        let mut y = neutral.clone();
        y.set_pressed(VrHand::Left, VrButton::Y, true);
        assert_eq!(action_from_frames(&neutral, &y), Some(Action::Retry));

        let left_down = VrInputFrame {
            left_stick: [0.0, -0.9],
            ..neutral.clone()
        };
        assert_eq!(
            action_from_frames(&neutral, &left_down),
            Some(Action::Offline)
        );
        assert_eq!(action_from_frames(&left_down, &left_down), None);
        let right_down = VrInputFrame {
            right_stick: [0.0, -0.9],
            ..neutral.clone()
        };
        assert_eq!(
            action_from_frames(&neutral, &right_down),
            Some(Action::Import)
        );

        // VrSetupInput uses VrInputState edges + config mapping.
        let mut input = VrSetupInput::new();
        assert_eq!(input.update(&InputConfig::default(), neutral.clone()), None);
        assert_eq!(
            input.update(&InputConfig::default(), a),
            Some(Action::Confirm)
        );
        assert_eq!(input.update(&InputConfig::default(), neutral.clone()), None);
        assert_eq!(input.update(&InputConfig::default(), b), Some(Action::Back));

        let output = VrControlOutput {
            taps: TAP_CONFIRM,
            ..Default::default()
        };
        assert_eq!(action_from_control_output(&output), Some(Action::Confirm));
        let output = VrControlOutput {
            taps: TAP_BACK,
            ..Default::default()
        };
        assert_eq!(action_from_control_output(&output), Some(Action::Back));
    }

    #[test]
    fn status_lines_show_code_link_progress_actions_and_controls() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("resources");
        fs::create_dir_all(&root).unwrap();
        let mut backend = MockBackend::new(&root, &dir.path().join("game"));
        backend.account = AccountSignal::Code {
            code: "ABC-DEF".into(),
            link: "https://example.invalid/link".into(),
        };
        let mut setup = setup_with(backend, &root);
        let _ = setup.poll();
        let lines = setup.status_lines();
        assert!(lines.iter().any(|line| line.contains("ABC-DEF")));
        assert!(
            lines
                .iter()
                .any(|line| line.contains("https://example.invalid/link"))
        );
        assert!(lines.iter().any(|line| line.contains("B")));

        setup.backend.account = AccountSignal::SignedIn("Alex".into());
        setup.backend.files = FilesSignal::Downloading {
            files: 1,
            files_total: 2,
            bytes: 500,
            bytes_total: 1000,
        };
        let _ = setup.poll();
        let lines = setup.status_lines();
        assert!(lines.iter().any(|line| line.contains("50%")), "{lines:?}");
        assert!(
            lines.iter().any(|line| line.contains("1 of 2 files")),
            "{lines:?}"
        );

        setup.backend.files = FilesSignal::Ready;
        setup.backend.preparer = PrepareSignal::Preparing("terrain 2/3".into());
        let _ = setup.poll();
        let lines = setup.status_lines();
        assert!(
            lines.iter().any(|line| line.contains("terrain 2/3")),
            "{lines:?}"
        );

        // Start screen lists its actions and a control hint.
        let mut fresh = VrSetup::with_backend(
            MockBackend::new(&root, &dir.path().join("game")),
            dir.path().join("empty-resources"),
            Vec::new(),
        );
        let _ = fresh.poll();
        let text = fresh.text();
        assert_eq!(
            text.actions
                .iter()
                .map(|hint| hint.action)
                .collect::<Vec<_>>(),
            vec![Action::Confirm, Action::Offline, Action::Import]
        );
        assert!(text.hint.contains("A / RT"));
        let lines = text.lines();
        assert!(lines.iter().any(|line| line.contains("A / RT")));
        assert!(lines.iter().any(|line| line.contains("Left stick")));
    }
}
