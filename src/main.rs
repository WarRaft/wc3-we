//! Runs the original World Editor's own code (worldedit.exe, 1.26a) with no
//! window of its. See the README.

mod controls;
mod headless;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use wc3_run::cpu::Cpu;
use wc3_run::{cpu, hook, loader, mem, win};

const USAGE: &str = "wc3-we save [--shadows] [--over <archive.mpq>] <the game's folder> <map> <to>   the map opened and saved by World Editor; --shadows: its war3map.shd made anew first (Calculate Shadows and Save Map); --over: the archive's files over the game's (a changed editor's UI\\TriggerData.txt)";

fn main() {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    if args.get(1) == Some(&"--shadows") {
        args.remove(1);
        // Read by the process the editor runs in. No other thread is there yet.
        unsafe { std::env::set_var(SHADOWS, "1") };
    }
    let done = match args[..] {
        ["save", game, map, to] => save(Path::new(game), Path::new(map), Path::new(to), None),
        ["save", "--over", over, game, map, to] => save(Path::new(game), Path::new(map), Path::new(to), Some(Path::new(over))),
        // The editor itself, in a process of its own: it ends as it likes.
        ["save-in", dir, from, to] => save_in(Path::new(dir), from, to),
        _ => Err(USAGE.into()),
    };
    if let Err(e) = done {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// Set: the shadow map made anew before the save.
const SHADOWS: &str = "WC3WE_SHADOWS";

/// Runs this program on the sandbox `dir`, waits for it no longer than
/// WC3WE_TIMEOUT seconds (600).
fn child(args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let limit = std::env::var("WC3WE_TIMEOUT").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(limit);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut p = std::process::Command::new(exe).args(args).spawn().map_err(|e| e.to_string())?;
    loop {
        match p.try_wait().map_err(|e| e.to_string())? {
            Some(s) if s.success() => return Ok(()),
            Some(s) => return Err(format!("World Editor failed: {s}")),
            None if std::time::Instant::now() > until => {
                let _ = p.kill();
                let _ = p.wait();
                return Err(format!("World Editor didn't end in {limit} s"));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
}

/// A folder the editor may write in, with the game's files linked: nothing
/// of its goes to the game's own.
fn sandbox(game: &Path) -> Result<PathBuf, String> {
    let at = std::env::temp_dir().join(format!("wc3-we-{}", std::process::id()));
    let said = |e: std::io::Error| format!("{}: {e}", at.display());
    std::fs::create_dir_all(&at).map_err(said)?;
    for e in std::fs::read_dir(game).map_err(|e| format!("{}: {e}", game.display()))?.flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy().to_ascii_lowercase();
        if n.ends_with(".mpq") || n.ends_with(".dll") || n.ends_with(".exe") {
            link(&e.path(), &at.join(&name)).map_err(said)?;
        }
    }
    Ok(at)
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}
#[cfg(windows)]
fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to).or_else(|_| std::fs::copy(from, to).map(|_| ()))
}

/// worldedit.exe in memory, its imports bound, nothing of it run yet.
fn load(dir: &Path) -> Result<(cpu::Backend, u32), String> {
    wc3_run::crash::install();
    // The editor writes JPEG (the minimap), which wc3-run's own doesn't:
    // the game's ijl15.dll. No other thread is there yet.
    unsafe { std::env::set_var("WC3RUN_IJL", "1") };
    let mut cpu = cpu::new().map_err(|e| e.to_string())?;
    win::provide(headless::get);
    win::thread::main_thread(&mut cpu).map_err(|e| e.to_string())?;
    win::fs::set_game(dir);
    win::set_command_line(&[]);
    loader::add_dir(dir);
    let base = loader::load(&mut cpu, "worldedit.exe", true)?.ok_or_else(|| format!("no worldedit.exe in {}", dir.display()))?;
    win::thread::set_image_base(base);
    Ok((cpu, base))
}

/// worldedit.exe's places (1.26a, its base 0x400000).
mod at {
    /// The graphics begun (`fastcall`: which in ECX).
    pub const GRAPHICS: u32 = 0x49_61B0;
    /// `CWorldEditFrame::CWorldEditFrame`.
    pub const FRAME_NEW: u32 = 0x4D_97A0;
    /// `CWorldEditFrame`: what its worlds are given with it.
    pub const FRAME_VIEW: u32 = 0x190;
    /// `CWorld::CWorld(view, frame)`, its size.
    pub const WORLD_NEW: u32 = 0x51_4150;
    pub const WORLD_SIZE: u32 = 0x140C;
    /// `CWorld`: a map opened (path, 0), saved (path).
    pub const WORLD_OPEN: u32 = 0x51_3350;
    pub const WORLD_SAVE: u32 = 0x51_1160;
    /// `CWorld::Terrain`, `CTerrain::MakeShadows` (`thiscall`).
    pub const WORLD_TERRAIN: u32 = 0x51_0F60;
    pub const SHADOWS_MAKE: u32 = 0x5A_4280;
    /// `CArchiveManager::Open` (a `fastcall` of one argument).
    pub const ARCHIVES: u32 = 0x4C_D2D0;
    /// `CTriggers::CheckSyntax` (`thiscall` (trigger or 0), not 0 when
    /// it's right).
    pub const CHECK_SYNTAX: u32 = 0x50_C1B0;
    /// `CTriggers::CheckAll` (`thiscall`): each trigger wrong, or with no
    /// `InitTrig_` of its own, turned off.
    pub const CHECK_ALL: u32 = 0x50_C3F0;
    /// Whether the progress box is shown.
    pub const PROGRESS: u32 = 0x83_B0D0;
}

/// The archive laid over the game's, in the sandbox.
const OVER: &str = "over.mpq";

static FRAME: AtomicU32 = AtomicU32::new(0);

/// The editor begun as Windows begins it, and once it waits for messages
/// `then` done with its frame; the process ends with what that gives.
fn editor(dir: &Path, then: impl Fn(&mut dyn Cpu, u32) -> Result<(), String> + Send + 'static) -> Result<(), String> {
    let (mut cpu, base) = load(dir)?;
    let said = |e: std::io::Error| e.to_string();
    // OpenGL (0), not Direct3D (1): the one that draws nothing here.
    hook::probe_mut(&mut cpu, at::GRAPHICS, 5, |r| r.ecx = 0).map_err(said)?;
    hook::probe(&mut cpu, at::FRAME_NEW, 7, |r| FRAME.store(r.ecx, Ordering::Relaxed)).map_err(said)?;
    // The map's code isn't checked (it's the game's JASS only, and a
    // trigger of vJASS or with no InitTrig_ would be turned off): written as it is, as JNGP has it.
    hook::replace(&mut cpu, at::CHECK_SYNTAX, 4, std::sync::Arc::new(|_| 1)).map_err(said)?;
    hook::replace(&mut cpu, at::CHECK_ALL, 0, std::sync::Arc::new(|_| 1)).map_err(said)?;
    if dir.join(OVER).is_file() {
        let (original, _) = hook::trampoline(at::ARCHIVES).map_err(said)?;
        let opened = std::sync::Arc::new(move |c: &mut wc3_run::cpu::Call| {
            let this = c.ecx;
            let done = hook::call_fast(c.cpu, original, this, 0, &[]);
            if let Some(open) = loader::find("storm.dll").and_then(|s| loader::export(s, "#266")) {
                // Over War3Patch.mpq (8).
                let handle = win::new_cstr("    ");
                if c.cpu.call(open, &[win::new_cstr(OVER), 9, 0, handle]) == 0 {
                    eprintln!("World Editor didn't open the archive to lay over the game's");
                }
            }
            u64::from(done)
        });
        hook::replace(&mut cpu, at::ARCHIVES, 0, opened).map_err(said)?;
    }
    headless::on_idle(move |c| {
        let frame = FRAME.load(Ordering::Relaxed);
        if frame == 0 {
            return false;
        }
        let done = then(c.cpu, frame);
        if let Err(e) = &done {
            eprintln!("{e}");
        }
        std::process::exit(done.is_err() as i32)
    });
    let entry = base + unsafe { mem::read_u32(base + mem::read_u32(base + 0x3C) + 40) };
    let code = cpu.call(entry, &[]);
    Err(format!("World Editor ended by itself: {code:#x}"))
}

/// `map` opened and saved by World Editor as `to`.
fn save(game: &Path, map: &Path, to: &Path, over: Option<&Path>) -> Result<(), String> {
    let dir = sandbox(&game.canonicalize().map_err(|e| format!("{}: {e}", game.display()))?)?;
    let ext = map.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let (from, made) = (format!("in.{ext}"), format!("out.{ext}"));
    let done = std::fs::copy(map, dir.join(&from))
        .map_err(|e| format!("{}: {e}", map.display()))
        .and_then(|_| over.map_or(Ok(0), |o| std::fs::copy(o, dir.join(OVER)).map_err(|e| format!("{}: {e}", o.display()))))
        .and_then(|_| child(&["save-in".as_ref(), dir.as_os_str(), from.as_ref(), made.as_ref()]))
        .and_then(|_| std::fs::copy([dir.join(&made), dir.join("out.w3x")].iter().find(|p| p.is_file()).unwrap_or(&dir.join(&made)), to).map_err(|e| format!("{}: {e}", to.display())));
    // Only links to the game's files, and copies.
    let _ = std::fs::remove_dir_all(&dir);
    done.map(|_| println!("{}", to.display()))
}

/// The sandbox's `from` saved as its `to`, as World Editor's own (unused)
/// batch does it (0x4D47C0).
fn save_in(dir: &Path, from: &str, to: &str) -> Result<(), String> {
    let (from, to) = (from.to_string(), to.to_string());
    editor(dir, move |cpu, frame| {
        unsafe { mem::write_u32(at::PROGRESS, 0) };
        let storm = loader::find("storm.dll").ok_or("no storm.dll")?;
        let alloc = loader::export(storm, "#401").ok_or("Storm has no #401")?;
        let guest = |n: &str| win::new_cstr(&format!("{}\\{n}", win::fs::ROOT));
        let world = cpu.call(alloc, &[at::WORLD_SIZE, win::new_cstr("wc3-we"), 0, 0]);
        let view = unsafe { mem::read_u32(frame + at::FRAME_VIEW) };
        hook::call_fast(cpu, at::WORLD_NEW, world, 0, &[view, frame]);
        log::info!("opening {from}");
        if hook::call_fast(cpu, at::WORLD_OPEN, world, 0, &[guest(&from), 0]) == 0 {
            return Err("World Editor didn't open the map".to_string());
        }
        if std::env::var_os(SHADOWS).is_some() {
            log::info!("making the shadow map");
            let terrain = hook::call_fast(cpu, at::WORLD_TERRAIN, world, 0, &[]);
            if hook::call_fast(cpu, at::SHADOWS_MAKE, terrain, 0, &[]) == 0 {
                return Err("World Editor didn't make the shadow map".to_string());
            }
        }
        log::info!("saving {to}");
        if hook::call_fast(cpu, at::WORLD_SAVE, world, 0, &[guest(&to)]) != 0 {
            return Ok(());
        }
        // A .w3m with The Frozen Throne's things (Blizzard's Undead02) is
        // a .w3x to it, whatever name is asked.
        if let Some(name) = to.strip_suffix(".w3m") {
            let to = format!("{name}.w3x");
            log::info!("saving {to}");
            if hook::call_fast(cpu, at::WORLD_SAVE, world, 0, &[guest(&to)]) != 0 {
                return Ok(());
            }
        }
        Err("World Editor didn't save the map".to_string())
    })
}
