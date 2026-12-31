mod common;
use anyhow::{Context, Result, ensure};
use libloading::Library;
use std::{
    ffi::{CStr, c_char, c_void},
    process::Command,
    time::{Duration, Instant},
};
type Ptr = *mut c_void;
struct Api {
    _ibus: Library,
    _glib: Library,
    _gobj: Library,
    init: unsafe extern "C" fn(),
    bus_new: unsafe extern "C" fn() -> Ptr,
    connected: unsafe extern "C" fn(Ptr) -> i32,
    global: unsafe extern "C" fn(Ptr, *const c_char) -> i32,
    create: unsafe extern "C" fn(Ptr, *const c_char) -> Ptr,
    capabilities: unsafe extern "C" fn(Ptr, u32),
    focus_in: unsafe extern "C" fn(Ptr),
    focus_out: unsafe extern "C" fn(Ptr),
    set_engine: unsafe extern "C" fn(Ptr, *const c_char),
    get_engine: unsafe extern "C" fn(Ptr) -> Ptr,
    engine_name: unsafe extern "C" fn(Ptr) -> *const c_char,
    key: unsafe extern "C" fn(Ptr, u32, u32, u32) -> i32,
    reset: unsafe extern "C" fn(Ptr),
    destroy: unsafe extern "C" fn(Ptr),
    unref: unsafe extern "C" fn(Ptr),
    text: unsafe extern "C" fn(Ptr) -> *const c_char,
    count: unsafe extern "C" fn(Ptr) -> u32,
    candidate: unsafe extern "C" fn(Ptr, u32) -> Ptr,
    iteration: unsafe extern "C" fn(Ptr, i32) -> i32,
    pending: unsafe extern "C" fn(Ptr) -> i32,
    connect: unsafe extern "C" fn(Ptr, *const c_char, unsafe extern "C" fn(), Ptr, Ptr, u32) -> u64,
}
impl Api {
    unsafe fn load() -> Result<Self> {
        unsafe {
            let i = Library::new("libibus-1.0.so.5")?;
            let g = Library::new("libglib-2.0.so.0")?;
            let o = Library::new("libgobject-2.0.so.0")?;
            macro_rules! sym {
                ($lib:ident,$name:literal) => {
                    *$lib.get(concat!($name, "\0").as_bytes())?
                };
            }
            Ok(Self {
                init: sym!(i, "ibus_init"),
                bus_new: sym!(i, "ibus_bus_new"),
                connected: sym!(i, "ibus_bus_is_connected"),
                global: sym!(i, "ibus_bus_set_global_engine"),
                create: sym!(i, "ibus_bus_create_input_context"),
                capabilities: sym!(i, "ibus_input_context_set_capabilities"),
                focus_in: sym!(i, "ibus_input_context_focus_in"),
                focus_out: sym!(i, "ibus_input_context_focus_out"),
                set_engine: sym!(i, "ibus_input_context_set_engine"),
                get_engine: sym!(i, "ibus_input_context_get_engine"),
                engine_name: sym!(i, "ibus_engine_desc_get_name"),
                key: sym!(i, "ibus_input_context_process_key_event"),
                reset: sym!(i, "ibus_input_context_reset"),
                destroy: sym!(i, "ibus_proxy_destroy"),
                unref: sym!(o, "g_object_unref"),
                text: sym!(i, "ibus_text_get_text"),
                count: sym!(i, "ibus_lookup_table_get_number_of_candidates"),
                candidate: sym!(i, "ibus_lookup_table_get_candidate"),
                iteration: sym!(g, "g_main_context_iteration"),
                pending: sym!(g, "g_main_context_pending"),
                connect: sym!(o, "g_signal_connect_data"),
                _ibus: i,
                _glib: g,
                _gobj: o,
            })
        }
    }
    fn drain(&self, seconds: f64) {
        let start = Instant::now();
        while start.elapsed().as_secs_f64() < seconds {
            unsafe {
                while (self.pending)(std::ptr::null_mut()) != 0 {
                    (self.iteration)(std::ptr::null_mut(), 0);
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn text(&self, p: Ptr) -> String {
        unsafe {
            let t = (self.text)(p);
            if t.is_null() {
                String::new()
            } else {
                CStr::from_ptr(t).to_string_lossy().into_owned()
            }
        }
    }
}
struct Events<'a> {
    api: &'a Api,
    commits: Vec<String>,
    menus: Vec<Vec<String>>,
    preedits: Vec<String>,
}
unsafe extern "C" fn commit(_: Ptr, t: Ptr, data: Ptr) {
    unsafe {
        let e = &mut *(data as *mut Events<'_>);
        e.commits.push(e.api.text(t));
    }
}
unsafe extern "C" fn preedit(_: Ptr, t: Ptr, _: u32, visible: i32, data: Ptr) {
    unsafe {
        let e = &mut *(data as *mut Events<'_>);
        e.preedits.push(if visible != 0 {
            e.api.text(t)
        } else {
            String::new()
        });
    }
}
unsafe extern "C" fn hide_preedit(_: Ptr, data: Ptr) {
    unsafe {
        (*(data as *mut Events<'_>)).preedits.push(String::new());
    }
}
unsafe extern "C" fn menu(_: Ptr, t: Ptr, visible: i32, data: Ptr) {
    unsafe {
        let e = &mut *(data as *mut Events<'_>);
        let mut items = Vec::new();
        if visible != 0 {
            for n in 0..(e.api.count)(t) {
                items.push(e.api.text((e.api.candidate)(t, n)));
            }
        }
        e.menus.push(items);
    }
}
unsafe extern "C" fn hide_menu(_: Ptr, data: Ptr) {
    unsafe {
        (*(data as *mut Events<'_>)).menus.push(Vec::new());
    }
}
fn main() -> Result<()> {
    common::require_container()?;
    let api = unsafe { Api::load()? };
    unsafe {
        (api.init)();
    }
    let _daemon = common::Daemon::spawn(Command::new("ibus-daemon").args([
        "--replace",
        "--xim",
        "--panel=disable",
        "--config=disable",
    ]))?;
    let mut bus = std::ptr::null_mut();
    for _ in 0..100 {
        bus = unsafe { (api.bus_new)() };
        if !bus.is_null() && unsafe { (api.connected)(bus) } != 0 {
            break;
        }
        api.drain(0.1);
    }
    ensure!(
        !bus.is_null() && unsafe { (api.connected)(bus) } != 0,
        "IBus daemon did not become available"
    );
    ensure!(
        unsafe { (api.global)(bus, c"rime".as_ptr()) } != 0,
        "Could not activate Rime"
    );
    let ctx = unsafe { (api.create)(bus, c"quick-hk-package-smoke".as_ptr()) };
    ensure!(!ctx.is_null(), "No IBus context");
    let events = std::cell::UnsafeCell::new(Events {
        api: &api,
        commits: Vec::new(),
        menus: Vec::new(),
        preedits: Vec::new(),
    });
    let data = events.get() as Ptr;
    let e = || unsafe { &*events.get() };
    unsafe {
        macro_rules! connect {
            ($name:literal,$f:ident,$ty:ty) => {
                (api.connect)(
                    ctx,
                    concat!($name, "\0").as_ptr().cast(),
                    std::mem::transmute::<$ty, unsafe extern "C" fn()>($f as $ty),
                    data,
                    std::ptr::null_mut(),
                    0,
                );
            };
        }
        connect!("commit-text", commit, unsafe extern "C" fn(Ptr, Ptr, Ptr));
        connect!(
            "update-preedit-text",
            preedit,
            unsafe extern "C" fn(Ptr, Ptr, u32, i32, Ptr)
        );
        connect!(
            "hide-preedit-text",
            hide_preedit,
            unsafe extern "C" fn(Ptr, Ptr)
        );
        connect!(
            "update-lookup-table",
            menu,
            unsafe extern "C" fn(Ptr, Ptr, i32, Ptr)
        );
        connect!(
            "hide-lookup-table",
            hide_menu,
            unsafe extern "C" fn(Ptr, Ptr)
        );
        (api.capabilities)(ctx, 1 | 4 | 8);
        (api.focus_in)(ctx);
        (api.set_engine)(ctx, c"rime".as_ptr());
    }
    let mut loaded = false;
    for _ in 0..100 {
        api.drain(0.1);
        let engine = unsafe { (api.get_engine)(ctx) };
        if !engine.is_null()
            && unsafe { CStr::from_ptr((api.engine_name)(engine)) }.to_bytes() == b"rime"
        {
            loaded = true;
            break;
        }
    }
    ensure!(loaded, "Rime frontend did not load");
    let key = |code: u32, mods: u32| {
        let result = unsafe { (api.key)(ctx, code, 0, mods) };
        api.drain(0.1);
        result != 0
    };
    let choose = |text: &str| -> Result<()> {
        let n = e()
            .menus
            .last()
            .context("No candidate menu")?
            .iter()
            .position(|s| s == text)
            .with_context(|| format!("Candidate {text} missing: {:?}", e().menus.last()))?;
        ensure!(key('1' as u32 + n as u32, 0), "Selection key unhandled");
        Ok(())
    };
    for ch in "of".chars() {
        ensure!(key(ch as u32, 0), "Typing key unhandled");
    }
    choose("你")?;
    ensure!(
        e().commits == ["你"],
        "Unexpected commits {:?}",
        e().commits
    );
    ensure!(
        e().menus
            .last()
            .is_some_and(|m| m.iter().any(|s| s == "好")),
        "Native plugin failed to provide suggestions"
    );
    ensure!(
        e().preedits.last().is_none_or(|s| s.is_empty()),
        "Suggestion leaked into preedit"
    );
    key(0xff53, 0);
    key(0xff51, 0);
    ensure!(
        e().commits == ["你"] && e().preedits.last().is_none_or(|s| s.is_empty()),
        "Browsing inserted suggestion"
    );
    choose("好")?;
    for ch in "of".chars() {
        key(ch as u32, 0);
    }
    choose("你")?;
    unsafe {
        (api.reset)(ctx);
    }
    api.drain(0.1);
    ensure!(
        e().menus.last().is_some_and(Vec::is_empty),
        "Reset resurrected suggestions"
    );
    ensure!(
        e().preedits.last().is_none_or(String::is_empty),
        "Reset left preedit"
    );
    unsafe {
        (api.focus_out)(ctx);
    }
    api.drain(0.1);
    unsafe {
        (api.focus_in)(ctx);
    }
    for ch in "vd".chars() {
        key(ch as u32, 0);
    }
    choose("好")?;
    ensure!(
        e().commits == ["你", "好", "你", "好"],
        "Unexpected commits {:?}",
        e().commits
    );
    for (code, punct) in [
        ("zb", "，"),
        ("zd", "。"),
        ("zf", "‧"),
        ("zk", "︰"),
        ("zt", "﹖"),
        ("zu", "﹗"),
    ] {
        unsafe {
            (api.reset)(ctx);
        }
        api.drain(0.1);
        for ch in code.chars().chain(['1']) {
            key(ch as u32, 0);
        }
        ensure!(
            e().commits.last().is_some_and(|s| s == punct),
            "Wrong punctuation {:?}",
            e().commits
        );
    }
    for (letters, mods) in [("HI", 0), ("HI", 2), ("HI", 1), ("hi", 3)] {
        unsafe {
            (api.reset)(ctx);
        }
        for ch in letters.chars() {
            ensure!(key(ch as u32, mods), "Uppercase key unhandled");
        }
        ensure!(
            e().menus
                .last()
                .and_then(|m| m.first())
                .is_some_and(|s| s == "我"),
            "Uppercase/Caps key code failed"
        );
        key('1' as u32, mods & 2);
        ensure!(
            e().commits.last().is_some_and(|s| s == "我"),
            "Wrong uppercase commit"
        );
    }
    unsafe {
        (api.destroy)(ctx);
        (api.unref)(ctx);
        (api.unref)(bus);
    }
    println!(
        "PASS IBus: 你好, predictions, reset, focus, punctuation, uppercase/Caps Lock/Shift codes"
    );
    Ok(())
}
