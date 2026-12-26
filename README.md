# wc3-we

The original World Editor (`worldedit.exe`, 1.26a) run without its window, on
macOS, Linux and Windows: its own code opens a map and saves it. The reference
our tools are checked against (wc3-build's script, the readers and writers of
the map's files), in place of guesses from maps.

## At a glance

- `wc3-we save [--shadows] [--over <archive.mpq>] <the game's folder> <map> <to>`: the map
  opened and saved by World Editor (about 10 s; a big one 40; four minutes for
  CruiserCommand). `--shadows`: `war3map.shd` made anew first (Calculate
  Shadows and Save Map), 3 to 15 minutes a map: give it `WC3WE_TIMEOUT`;
  billboards cast none, there being no camera for them to face. `--over`: an archive whose files go over the game's (a
  changed editor's `UI\TriggerData.txt`). Nothing is written in the game's
  folder: the editor runs in a temporary one, the game's files linked.
- `WC3WE_TIMEOUT`: seconds it's given (600). `RUST_LOG=wc3_we=info`: its
  steps; `wc3_we=debug`: each window it makes.
- What the editor would say in a box goes to stderr (`World Editor: ...`);
  a question is answered yes.
- Failed: exit code 1.
- A `.w3m` with The Frozen Throne's things in it (Blizzard's `Undead02`) World
  Editor saves only as a `.w3x`: what `<to>` then holds, whatever its name.

- A whole check of our tools by it: `wc3 check-we` (wc3-rs), by MCP
  `map_check_we` (`--shadows`: the shadows too); they find it in PATH, by `WC3_WE`, or in wc3's data folder
  (`~/Library/Application Support/wc3/wc3-we`, a link).

## Rules

- The x86 emulator, the loader, hooks, files, memory and threads are
  wc3-run's. Here is only what an editor asks beyond the game: windows with
  nobody looking. A hole in what both use is filled in wc3-run.
- worldedit.exe isn't ours: never committed, the user's own is run.
- What's read of it is named in `symbols/worldedit.exe-1.26a.toml` in the
  same commit. To read it: `../wc3-run/tools/ghidra/decompile.sh
  <game>/worldedit.exe <addr>...` (and `refs.sh`).

## How

- `src/main.rs`: worldedit.exe begun at its entry as Windows begins it; its
  graphics made OpenGL; once it waits for messages (the frame, palettes and
  data all up), a `CWorld` is made, opened and saved as its own unused batch
  (0x4D47C0) does it. The editor runs in a process of its own, as it may end
  however it likes.
- The map's code isn't checked on a save, as JNGP has it: World Editor's check
  knows the game's JASS only and turns a vJASS trigger off (`CTriggers::
  CheckSyntax`, `CheckAll` replaced). So the script has all the map's code.
- `--over`: opened by Storm over `War3Patch.mpq`, after the game's archives
  (`CArchiveManager::Open`).
- `src/headless.rs`: user32, gdi32, opengl32 (no picture), comctl32, the
  shell, COM: given to wc3-run by `win::provide`, asked before its own.
- `src/controls.rs`: what combo boxes, lists, trees and tabs remember (the
  editor reads its choices back from them).
- The minimap's JPEG is the game's `ijl15.dll`'s.

## Status

Opened and saved, the files extracted and compared (2026-12-15):

| Map | Result |
|---|---|
| Kanibals Kitchen, Wild Forest, DeadSoul, Edemium, three-corridors | saved |
| CruiserCommand | saved, its project's `TriggerData.patch.txt` given with `--over` |
| Blizzard's 196 (`War3.mpq`, `War3x.mpq`) | saved |
| Black Shield Fortress | needs a changed `TriggerData.txt` we don't have; the editor says so |

What differs after a save, the rest byte for byte:

- `war3map.w3i`: the saves' count and the editor's build (6059).
- `war3map.j`: the date; a protected or JNGP map's is written anew from its
  `war3map.wtg` (the preprocessor's script isn't World Editor's).
- `war3map.wts`: the comments, in the editor's language.
- `war3mapMap.blp`: compressed again.
- `(attributes)`.

Open:

- `war3map.doo`, `war3mapUnits.doo`: some angles differ in the last bit.
  Whether Windows' World Editor does the same isn't checked (the VM).
- `SetSoundDuration` is missing for sounds whose length Miles is asked
  (DeadSoul): no sound here. Don't compare sounds' lines.
