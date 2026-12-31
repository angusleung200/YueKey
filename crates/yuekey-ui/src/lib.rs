use anyhow::{Context, Result, ensure};
use slint::{ComponentHandle, Model, ModelRc, SharedString};
use std::{cell::RefCell, path::Path, rc::Rc, sync::mpsc, time::Duration};
use yuekey_core::{Settings, VERSION};

slint::include_modules!();

#[derive(Default, Debug, Clone)]
pub struct Status {
    pub typing_ready: bool,
    pub speech_ready: bool,
    pub enabled: bool,
    pub microphones: Vec<(String, String)>,
    pub folder: String,
    pub message: String,
    pub hint: String,
}

pub trait Backend: Send + 'static {
    fn status(&mut self) -> Status;
    fn perform(&mut self, action: Action, settings: Settings) -> Result<String>;
    fn tick(&mut self) {}
    fn poll(&mut self) -> Option<Status> {
        None
    }
}

const SWITCH_KEYS: [&str; 4] = ["Shift_L", "Shift_R", "Control_L", "none"];
const CONTROL_KEYS: [&str; 2] = ["Control_L", "Control_R"];
const THEMES: [&str; 2] = ["light", "dark"];

fn index(choices: &[&str], key: &str) -> i32 {
    choices.iter().position(|&v| v == key).unwrap_or_default() as i32
}
fn preferences(s: &Settings) -> Preferences {
    Preferences {
        horizontal: s.horizontal,
        page_size: s.page_size.into(),
        font_size: s.font_size.into(),
        learning: s.learning,
        prediction: s.prediction,
        show_candidates: s.show_candidates,
        ascii_punctuation: s.ascii_punctuation,
        theme: index(&THEMES, &s.theme),
        switch_key: index(&SWITCH_KEYS, &s.switch_key),
        dictation_enabled: s.dictation_enabled,
        dictation_key: index(&CONTROL_KEYS, &s.dictation_key),
        microphone: 0,
        dictation_punctuation: s.dictation_punctuation,
    }
}

fn read(p: Preferences, ids: &[String]) -> Result<Settings> {
    let choice = |options: &[&str], id: i32| {
        options
            .get(id as usize)
            .map(|s| s.to_string())
            .context("Choose a valid option")
    };
    let s = Settings {
        horizontal: p.horizontal,
        page_size: p.page_size.try_into()?,
        font_size: p.font_size.try_into()?,
        learning: p.learning,
        prediction: p.prediction,
        show_candidates: p.show_candidates,
        ascii_punctuation: p.ascii_punctuation,
        theme: choice(&THEMES, p.theme)?,
        switch_key: choice(&SWITCH_KEYS, p.switch_key)?,
        dictation_enabled: p.dictation_enabled,
        dictation_key: choice(&CONTROL_KEYS, p.dictation_key)?,
        dictation_microphone: ids
            .get(p.microphone as usize)
            .cloned()
            .context("Choose a microphone")?,
        dictation_punctuation: p.dictation_punctuation,
    };
    s.validate()?;
    Ok(s)
}

fn status(ui: &SettingsWindow, mut state: Status, ids: &mut Vec<String>) {
    let mut prefs = ui.get_prefs();
    let selected = ids
        .get(prefs.microphone as usize)
        .map(String::as_str)
        .unwrap_or("default");
    if !state.microphones.iter().any(|(id, _)| id == "default") {
        state
            .microphones
            .insert(0, ("default".into(), "系統預設 · System default".into()));
    }
    prefs.microphone = state
        .microphones
        .iter()
        .position(|(id, _)| id == selected)
        .unwrap_or_else(|| {
            state.microphones.push((
                selected.to_owned(),
                format!("未連接 · Unavailable: {selected}"),
            ));
            state.microphones.len() - 1
        }) as i32;
    let (new_ids, labels): (Vec<_>, Vec<SharedString>) = state
        .microphones
        .into_iter()
        .map(|(id, label)| (id, label.into()))
        .unzip();
    if *ids != new_ids || !ui.get_microphones().iter().eq(labels.iter().cloned()) {
        ui.set_microphones(ModelRc::from(labels.as_slice()));
        *ids = new_ids;
    }
    prefs.dictation_enabled = state.enabled;
    ui.set_prefs(prefs);
    ui.set_typing_ready(state.typing_ready);
    ui.set_speech_ready(state.speech_ready);
    ui.set_fcitx(state.folder.contains("fcitx5"));
    ui.set_folder(state.folder.into());
    ui.set_hint(state.hint.into());
    if !state.message.is_empty() {
        ui.set_message(state.message.into());
    }
}

fn window(settings: &Settings) -> Result<SettingsWindow> {
    let ui = SettingsWindow::new()?;
    #[cfg(target_os = "linux")]
    slint::set_xdg_app_id("org.quick_hk.Settings")?;
    ui.set_version(VERSION.into());
    ui.set_windows(cfg!(windows));
    ui.set_prefs(preferences(settings));
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        if weak.upgrade().is_some_and(|w| w.get_busy()) {
            slint::CloseRequestResponse::KeepWindowShown
        } else {
            slint::CloseRequestResponse::HideWindow
        }
    });
    Ok(ui)
}

pub fn run(
    mut backend: impl Backend,
    settings: Settings,
    load_error: Option<String>,
    background: bool,
) -> Result<()> {
    let ui = window(&settings)?;
    ui.set_busy(true);
    if cfg!(windows) {
        ui.set_message("正在檢查速成輸入… · Checking typing…".into());
    }
    let ids = Rc::new(RefCell::new(vec![settings.dictation_microphone]));
    let (tx, rx) = mpsc::channel::<(Action, Settings)>();
    let (events, receive) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        if events
            .send((
                backend.status(),
                Some(load_error.map_or_else(
                    || Ok(String::new()),
                    |e| {
                        Err(format!(
                            "{e}\nDefaults are shown. Save changes to replace these settings."
                        ))
                    },
                )),
            ))
            .is_err()
        {
            return;
        }
        loop {
            let event = match rx.recv_timeout(Duration::from_millis(20)) {
                Ok((action, settings)) => {
                    let result = backend
                        .perform(action, settings)
                        .map_err(|e| format!("{e:#}"));
                    Some((backend.status(), Some(result)))
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    backend.tick();
                    backend.poll().map(|s| (s, None))
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            if let Some(event) = event
                && events.send(event).is_err()
            {
                break;
            }
        }
    });
    let weak = ui.as_weak();
    let devices = ids.clone();
    ui.on_perform(move |action| {
        let Some(w) = weak.upgrade() else { return };
        if w.get_busy() {
            return;
        }
        let mut prefs = w.get_prefs();
        if action == Action::ToggleVoice {
            prefs.dictation_enabled = !prefs.dictation_enabled;
        }
        let result = read(prefs, &devices.borrow())
            .and_then(|s| tx.send((action, s)).context("Settings worker stopped"));
        w.set_busy(result.is_ok());
        w.set_failed(result.is_err());
        w.set_message(match result {
            Ok(_) => "正在處理… · Working…".into(),
            Err(e) => e.to_string().into(),
        });
    });
    let weak = ui.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(20),
        move || {
            let Some(w) = weak.upgrade() else { return };
            loop {
                match receive.try_recv() {
                    Ok((state, result)) => {
                        status(&w, state, &mut ids.borrow_mut());
                        if let Some(result) = result {
                            w.set_busy(false);
                            w.set_failed(result.is_err());
                            let msg = result.unwrap_or_else(|e| e);
                            if !msg.is_empty() {
                                w.set_message(msg.into());
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        w.set_busy(false);
                        w.set_failed(true);
                        w.set_message("Settings worker stopped".into());
                        break;
                    }
                }
            }
        },
    );
    ui.show()?;
    if background {
        ui.window().set_minimized(true);
    }
    let result = slint::run_event_loop();
    timer.stop();
    ui.hide()?;
    drop(ui);
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("Settings worker failed"))?;
    result?;
    Ok(())
}

pub fn self_test(dir: &Path) -> Result<Vec<String>> {
    let ui = window(&Settings::default())?;
    let mut ids = vec!["default".to_owned()];
    status(
        &ui,
        Status {
            microphones: vec![("device".into(), "USB".into())],
            ..Status::default()
        },
        &mut ids,
    );
    let mut prefs = ui.get_prefs();
    prefs.microphone = 1;
    ui.set_prefs(prefs);
    status(&ui, Status::default(), &mut ids);
    ensure!(
        read(ui.get_prefs(), &ids)?.dictation_microphone == "device"
            && ui
                .get_microphones()
                .row_data(1)
                .is_some_and(|label| label.contains("Unavailable")),
        "Unplugged microphone selection was lost"
    );
    status(
        &ui,
        Status {
            microphones: vec![("device".into(), "USB".into())],
            ..Status::default()
        },
        &mut ids,
    );
    ensure!(
        ui.get_microphones()
            .row_data(1)
            .is_some_and(|label| label == "USB"),
        "Reconnected microphone remained unavailable"
    );
    ui.set_prefs(preferences(&Settings::default()));
    status(
        &ui,
        Status {
            typing_ready: true,
            speech_ready: true,
            hint: if cfg!(windows) {
                "小狼毫已啟用，港式速成已載入。 · Weasel is enabled and Quick is loaded.".into()
            } else {
                String::new()
            },
            ..Status::default()
        },
        &mut ids,
    );
    ui.set_practice("你好".into());
    ui.show()?;
    let dir = dir.to_path_buf();
    std::fs::create_dir_all(&dir)?;
    let timer = slint::Timer::default();
    let names = Rc::new(RefCell::new(Vec::new()));
    let captured = names.clone();
    let failure = Rc::new(RefCell::new(None));
    let errors = failure.clone();
    let weak = ui.as_weak();
    let step = std::cell::Cell::new(0usize);
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(110),
        move || {
            let Some(w) = weak.upgrade() else { return };
            let i = step.get();
            let page = (i / 2) % 4;
            let (width, height) = if i < 8 { (960, 700) } else { (860, 620) };
            if i.is_multiple_of(2) {
                if cfg!(windows) && i == 8 {
                    w.set_typing_ready(false);
                    w.set_hint(
                        "小狼毫未在目前帳戶啟用。 · Weasel is disabled for this user.".into(),
                    );
                    w.set_message(
                        "速成未就緒，請按「檢查並修復」。 · Typing needs attention.".into(),
                    );
                }
                w.window()
                    .set_size(slint::LogicalSize::new(width as f32, height as f32));
                w.invoke_navigate(page as i32);
            } else {
                let capture = || -> Result<()> {
                    ensure!(
                        w.get_page() == page as i32 && w.get_practice() == "你好",
                        "Page or practice entry changed"
                    );
                    ensure!(
                        read(w.get_prefs(), &ids)? == Settings::default(),
                        "Settings changed during navigation"
                    );
                    let shot = w.window().take_snapshot()?;
                    let scale = w.window().scale_factor();
                    ensure!(
                        shot.width() > 0
                            && shot.height() > 0
                            && shot.width() <= (width as f32 * scale).round() as u32 + 2
                            && shot.height() <= (height as f32 * scale).round() as u32 + 2,
                        "Layout exceeded requested size"
                    );
                    let name = format!(
                        "{}-{width}x{height}",
                        ["overview", "typing", "voice", "advanced"][page]
                    );
                    image::save_buffer(
                        dir.join(format!("ui-{name}.png")),
                        shot.as_bytes(),
                        shot.width(),
                        shot.height(),
                        image::ColorType::Rgba8,
                    )?;
                    captured.borrow_mut().push(name);
                    Ok(())
                };
                if let Err(e) = capture() {
                    *errors.borrow_mut() = Some(e);
                }
            }
            if i == 15 || errors.borrow().is_some() {
                let _ = slint::quit_event_loop();
            }
            step.set(i + 1);
        },
    );
    slint::run_event_loop()?;
    timer.stop();
    if let Some(e) = failure.take() {
        return Err(e);
    }
    ensure!(
        names.borrow().len() == 8,
        "Expected all pages at both sizes"
    );
    Ok(names.take())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_all_controls() {
        let s = Settings {
            horizontal: false,
            page_size: 5,
            font_size: 30,
            learning: false,
            prediction: false,
            show_candidates: false,
            ascii_punctuation: true,
            theme: "dark".into(),
            switch_key: "Control_L".into(),
            dictation_enabled: true,
            dictation_key: "Control_R".into(),
            dictation_microphone: "咪".into(),
            dictation_punctuation: false,
        };
        assert_eq!(read(preferences(&s), &["咪".into()]).unwrap(), s);
    }
}
