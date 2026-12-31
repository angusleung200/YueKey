mod common;
use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};
use zbus::{
    blocking::{Connection, connection::Builder},
    interface,
    zvariant::{Array, OwnedObjectPath, Structure},
};
const SERVICE: &str = "org.fcitx.Fcitx5";
const IC: &str = "org.fcitx.Fcitx.InputContext1";
const BRIDGE: &str = "org.quick_hk.FcitxDictation";
const BRIDGE_PATH: &str = "/org/quick_hk/FcitxDictation";
#[derive(Default)]
struct Events {
    commits: Vec<String>,
    menus: Vec<Vec<String>>,
    preedits: Vec<String>,
    errors: Vec<String>,
}
struct Context {
    bus: Connection,
    path: String,
    rx: Receiver<zbus::Message>,
    events: Events,
}
impl Context {
    fn drain(&mut self, seconds: f64) {
        let events = &mut self.events;
        common::drain(&self.rx, Duration::from_secs_f64(seconds), |m| {
            let member = m
                .header()
                .member()
                .map(|s| s.to_string())
                .unwrap_or_default();
            let mut parse = || -> Result<()> {
                let message_body = m.body();
                let body: Structure<'_> = message_body.deserialize()?;
                let fields = body.fields();
                match member.as_str() {
                    "CommitString" => events
                        .commits
                        .push(fields[0].downcast_ref::<&str>()?.into()),
                    "UpdateClientSideUI" => {
                        let candidates = fields[4].downcast_ref::<&Array<'_>>()?;
                        let mut menu = Vec::new();
                        for v in candidates.inner() {
                            let pair = v.downcast_ref::<&Structure<'_>>()?;
                            menu.push(pair.fields()[1].downcast_ref::<&str>()?.into());
                        }
                        events.menus.push(menu);
                    }
                    "UpdateFormattedPreedit" => {
                        let values = fields[0].downcast_ref::<&Array<'_>>()?;
                        let mut text = String::new();
                        for v in values.inner() {
                            let pair = v.downcast_ref::<&Structure<'_>>()?;
                            text.push_str(pair.fields()[0].downcast_ref::<&str>()?);
                        }
                        events.preedits.push(text);
                    }
                    _ => {}
                }
                Ok(())
            };
            if let Err(e) = parse() {
                events.errors.push(format!("{member}: {e}"));
            }
        });
    }
    fn method<B: serde::Serialize + zbus::zvariant::DynamicType>(
        &mut self,
        name: &str,
        args: &B,
    ) -> Result<()> {
        common::call::<(), _>(&self.bus, SERVICE, &self.path, IC, name, args)?;
        self.drain(0.1);
        Ok(())
    }
    fn key(&mut self, sym: u32, mods: u32, release: bool) -> Result<bool> {
        let handled = common::call(
            &self.bus,
            SERVICE,
            &self.path,
            IC,
            "ProcessKeyEvent",
            &(sym, 0u32, mods, release, 0u32),
        )?;
        self.drain(0.1);
        Ok(handled)
    }
    fn type_text(&mut self, text: &str) -> Result<()> {
        for ch in text.chars() {
            ensure!(self.key(ch as u32, 0, false)?, "Key unhandled: {ch}");
        }
        Ok(())
    }
    fn choose(&mut self, text: &str) -> Result<()> {
        let index = self
            .events
            .menus
            .last()
            .and_then(|m| m.iter().position(|s| s == text))
            .with_context(|| {
                format!(
                    "Missing candidate {text}: {:?}, errors {:?}",
                    self.events.menus.last(),
                    self.events.errors
                )
            })?;
        self.key('1' as u32 + index as u32, 0, false)?;
        Ok(())
    }
    fn double(&mut self, sym: u32) -> Result<()> {
        for release in [false, true, false, true] {
            self.key(sym, 0, release)?;
        }
        Ok(())
    }
}
fn bridge<
    R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    B: serde::Serialize + zbus::zvariant::DynamicType,
>(
    bus: &Connection,
    name: &str,
    args: &B,
) -> Result<R> {
    common::call(bus, BRIDGE, BRIDGE_PATH, BRIDGE, name, args)
}
struct Producer(Sender<(String, String)>);
#[interface(name = "org.quick_hk.Dictation")]
impl Producer {
    fn toggle(&self, id: &str) {
        let _ = self.0.send(("Toggle".into(), id.into()));
    }
    fn cancel(&self, id: &str) {
        let _ = self.0.send(("Cancel".into(), id.into()));
    }
}
fn receive(
    rx: &Receiver<(String, String)>,
    toggles: &mut Vec<String>,
    cancelled: &mut Vec<String>,
) {
    std::thread::sleep(Duration::from_millis(30));
    for (k, id) in rx.try_iter() {
        if k == "Toggle" {
            toggles.push(id);
        } else {
            cancelled.push(id);
        }
    }
}
fn start(
    ctx: &mut Context,
    rx: &Receiver<(String, String)>,
    toggles: &mut Vec<String>,
    cancelled: &mut Vec<String>,
) -> Result<String> {
    ctx.method("Reset", &())?;
    let before = toggles.len();
    ctx.double(0xffe3)?;
    receive(rx, toggles, cancelled);
    ensure!(toggles.len() == before + 1, "Double Ctrl did not start");
    Ok(toggles.last().unwrap().clone())
}
fn dictation(ctx: &mut Context) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let producer = Builder::session()?
        .name("org.quick_hk.Dictation")?
        .serve_at("/org/quick_hk/Dictation", Producer(tx))?
        .method_timeout(Duration::from_secs(2))
        .build()?;
    let (mut toggles, mut cancelled) = (Vec::new(), Vec::new());
    ensure!(
        !bridge::<bool, _>(&ctx.bus, "Configure", &(true, "Control_L"))?,
        "Unauthorized configuration accepted"
    );
    ensure!(
        bridge::<bool, _>(&producer, "Configure", &(true, "Control_L"))?,
        "Configuration rejected"
    );
    let id = start(ctx, &rx, &mut toggles, &mut cancelled)?;
    let snapshot: String = bridge(&producer, "Snapshot", &())?;
    ensure!(
        serde_json::from_str::<Value>(&snapshot)?["allowed"] == true,
        "Focused field not allowed"
    );
    ensure!(
        !bridge::<bool, _>(&producer, "QueueResult", &(&id, "premature"))?,
        "Premature result accepted"
    );
    ctx.double(0xffe3)?;
    receive(&rx, &mut toggles, &mut cancelled);
    ensure!(
        toggles[toggles.len() - 2..] == [id.clone(), id.clone()],
        "Stop did not match request"
    );
    ensure!(
        !bridge::<bool, _>(&ctx.bus, "QueueResult", &(&id, "unauthorized"))?,
        "Unauthorized result accepted"
    );
    let before = ctx.events.commits.len();
    ensure!(
        bridge::<bool, _>(&producer, "QueueResult", &(&id, "我，𨋢"))?,
        "Valid result rejected"
    );
    ctx.drain(0.1);
    ensure!(
        ctx.events.commits[before..] == ["我，𨋢"],
        "Unicode result not committed once"
    );
    ensure!(
        !bridge::<bool, _>(&producer, "QueueResult", &(&id, "duplicate"))?,
        "Duplicate accepted"
    );
    for invalidate in 0..5 {
        let id = start(ctx, &rx, &mut toggles, &mut cancelled)?;
        match invalidate {
            0 => ctx.method("Reset", &())?,
            1 => ctx.method("FocusOut", &())?,
            2 => ctx.method("SetCursorRect", &(10i32, 20i32, 5i32, 20i32))?,
            3 => {
                ctx.key(0xff1b, 0, false)?;
            }
            _ => {
                ctx.key('a' as u32, 0, false)?;
            }
        }
        receive(&rx, &mut toggles, &mut cancelled);
        ensure!(cancelled.contains(&id), "Field change did not cancel");
        ensure!(
            !bridge::<bool, _>(&producer, "QueueResult", &(&id, "stale"))?,
            "Stale result accepted"
        );
        ctx.method("FocusIn", &())?;
    }
    let capabilities = (1u64 << 1) | (1 << 4) | (1 << 39);
    for flag in [1u64 << 3, 1 << 36, 1 << 40] {
        let id = start(ctx, &rx, &mut toggles, &mut cancelled)?;
        ctx.method("SetCapability", &(capabilities | flag,))?;
        receive(&rx, &mut toggles, &mut cancelled);
        ensure!(cancelled.contains(&id), "Secure field did not cancel");
        let snapshot: String = bridge(&producer, "Snapshot", &())?;
        ensure!(
            serde_json::from_str::<Value>(&snapshot)?["allowed"] == false,
            "Secure field allowed dictation"
        );
        let before = toggles.len();
        ctx.double(0xffe3)?;
        receive(&rx, &mut toggles, &mut cancelled);
        ensure!(toggles.len() == before, "Secure field started recording");
        ensure!(
            !bridge::<bool, _>(&producer, "QueueResult", &(&id, "secure"))?,
            "Secure field accepted result"
        );
        ctx.method("SetCapability", &(capabilities,))?;
    }
    ctx.method("Reset", &())?;
    ctx.key(0xffe1, 0, false)?;
    ctx.key(0xffe1, 0, true)?;
    let snapshot: String = bridge(&producer, "Snapshot", &())?;
    ensure!(
        serde_json::from_str::<Value>(&snapshot)?["allowed"] == false,
        "ASCII mode allowed dictation"
    );
    ctx.key(0xffe1, 0, false)?;
    ctx.key(0xffe1, 0, true)?;
    ensure!(
        bridge::<bool, _>(&producer, "Configure", &(true, "Control_R"))?,
        "Right Ctrl configuration rejected"
    );
    let count = toggles.len();
    ctx.double(0xffe3)?;
    receive(&rx, &mut toggles, &mut cancelled);
    ensure!(toggles.len() == count, "Wrong Control key started");
    ctx.double(0xffe4)?;
    receive(&rx, &mut toggles, &mut cancelled);
    ensure!(toggles.len() == count + 1, "Right Control did not start");
    producer.close()?;
    ctx.drain(0.1);
    let snapshot: String = bridge(&ctx.bus, "Snapshot", &())?;
    ensure!(
        serde_json::from_str::<Value>(&snapshot)?["allowed"] == false,
        "Controller loss remained enabled"
    );
    println!(
        "PASS Fcitx dictation: double Ctrl, Unicode once, authorization, secure fields, focus/reset/cursor/keys, ASCII mode, right Ctrl, owner loss"
    );
    Ok(())
}
fn main() -> Result<()> {
    common::require_container()?;
    let home = PathBuf::from(env::var_os("HOME").context("HOME missing")?);
    let profile = home.join(".config/fcitx5/profile");
    fs::create_dir_all(profile.parent().unwrap())?;
    fs::write(
        &profile,
        "[Groups/0]\nName=Default\nDefault Layout=us\nDefaultIM=rime\n\n[Groups/0/Items/0]\nName=keyboard-us\nLayout=\n\n[Groups/0/Items/1]\nName=rime\nLayout=\n\n[GroupOrder]\n0=Default\n",
    )?;
    let log = tempfile::NamedTempFile::new()?;
    let _daemon = common::Daemon::spawn(
        Command::new("fcitx5")
            .args(["--disable=wayland,waylandim,xim,kimpanel", "--keep"])
            .env("FCITX_X11_USE_CLIENT_SIDE_UI", "1")
            .stdout(log.reopen()?)
            .stderr(log.reopen()?),
    )?;
    let bus = common::bus()?;
    let mut path = None;
    for _ in 0..100 {
        let create: Result<(OwnedObjectPath, Vec<u8>)> = common::call(
            &bus,
            SERVICE,
            "/org/freedesktop/portal/inputmethod",
            "org.fcitx.Fcitx.InputMethod1",
            "CreateInputContext",
            &(vec![
                ("program".to_string(), "quick-hk-package-smoke".to_string()),
                ("display".into(), format!("x11:{}", env::var("DISPLAY")?)),
            ],),
        );
        if let Ok((p, _)) = create {
            path = Some(p.to_string());
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let path = path.with_context(|| {
        format!(
            "Fcitx D-Bus frontend did not start: {}",
            fs::read_to_string(log.path()).unwrap_or_default()
        )
    })?;
    let rx = common::signal_receiver(&bus, SERVICE, &path, IC)?;
    let mut ctx = Context {
        bus,
        path,
        rx,
        events: Events::default(),
    };
    ctx.method("SetSupportedCapability", &((1u64 << 42) - 1,))?;
    ctx.method("SetCapability", &((1u64 << 1) | (1 << 4) | (1 << 39),))?;
    ctx.method("FocusIn", &())?;
    common::call::<(), _>(
        &ctx.bus,
        SERVICE,
        "/controller",
        "org.fcitx.Fcitx.Controller1",
        "Activate",
        &(),
    )?;
    common::call::<(), _>(
        &ctx.bus,
        SERVICE,
        "/controller",
        "org.fcitx.Fcitx.Controller1",
        "SetCurrentIM",
        &("rime",),
    )?;
    ctx.drain(0.5);
    for _ in 0..100 {
        ctx.method("Reset", &())?;
        ctx.type_text("of")?;
        if ctx
            .events
            .menus
            .last()
            .is_some_and(|m| m.iter().any(|s| s == "你"))
        {
            break;
        }
        ctx.drain(0.1);
    }
    ctx.choose("你")?;
    ensure!(ctx.events.commits == ["你"], "Wrong initial commit");
    ensure!(
        ctx.events
            .menus
            .last()
            .is_some_and(|m| m.iter().any(|s| s == "好")),
        "Native prediction plugin did not load"
    );
    ensure!(
        ctx.events.preedits.last().is_none_or(String::is_empty),
        "Prediction leaked into preedit"
    );
    ctx.key(0xff53, 0, false)?;
    ctx.key(0xff51, 0, false)?;
    ensure!(
        ctx.events.commits == ["你"] && ctx.events.preedits.last().is_none_or(String::is_empty),
        "Browsing inserted suggestion"
    );
    ctx.choose("好")?;
    ctx.type_text("of")?;
    ctx.choose("你")?;
    ctx.method("Reset", &())?;
    ensure!(
        ctx.events.menus.last().is_some_and(Vec::is_empty),
        "Reset resurrected suggestions"
    );
    ensure!(
        ctx.events.preedits.last().is_none_or(String::is_empty),
        "Reset left continuation preedit"
    );
    ctx.method("FocusOut", &())?;
    ctx.method("FocusIn", &())?;
    ctx.type_text("vd")?;
    ctx.choose("好")?;
    ensure!(
        ctx.events.commits == ["你", "好", "你", "好"],
        "Wrong 你好 commits"
    );
    for (code, punctuation) in [
        ("zb", "，"),
        ("zd", "。"),
        ("zf", "‧"),
        ("zk", "︰"),
        ("zt", "﹖"),
        ("zu", "﹗"),
    ] {
        ctx.method("Reset", &())?;
        ctx.type_text(&format!("{code}1"))?;
        ensure!(
            ctx.events.commits.last().is_some_and(|s| s == punctuation),
            "Wrong punctuation"
        );
    }
    for (letters, mods) in [("HI", 0), ("HI", 2), ("HI", 1), ("hi", 3)] {
        ctx.method("Reset", &())?;
        for ch in letters.chars() {
            ensure!(ctx.key(ch as u32, mods, false)?, "Uppercase key unhandled");
        }
        ensure!(
            ctx.events
                .menus
                .last()
                .and_then(|m| m.first())
                .is_some_and(|s| s == "我"),
            "Uppercase/Caps Lock code failed"
        );
        ctx.key('1' as u32, mods & 2, false)?;
        ensure!(
            ctx.events.commits.last().is_some_and(|s| s == "我"),
            "Wrong uppercase commit"
        );
    }
    println!(
        "PASS Fcitx5: 你好, predictions, reset, focus, punctuation, uppercase/Caps Lock/Shift codes"
    );
    dictation(&mut ctx)?;
    ctx.method("DestroyIC", &())?;
    Ok(())
}
