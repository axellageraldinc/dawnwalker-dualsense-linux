# tbod-ds-configurer

A standalone Rust GUI application and bundled UE4SS Lua mod for configuring Sony DualSense controller remaps and adaptive triggers in **The Blood of Dawnwalker** on Linux.

## Features

- **Controller Remap (Default Preset):**
  - All 14 remappable DualSense buttons with exact in-game action labels (`Block`, `Focus`, `Attack`, `Shadowstep`, `Jump`, `Crouch`, `Interact`, `Draw Weapon`, `Sprint`, `Lock Target`, and all 4 Quickslots).
  - Automatic conflict resolution: assigning a button already bound to another action swaps the two so nothing is left unbound.
  - One-click **Reset to Default**, **Apply / Save**, and **Install / Update UE4SS Mod**.
- **Bundled UE4SS Lua Mod (`lua/main.lua`):**
  - Dependency-free JSON config parser.
  - Snapshots all mapping names before applying `MapPlayerKey`, supporting arbitrary multi-way button permutations without periodic polling or stutters.
  - Automatically disables `DawnwalkerR1SquareSwap` in `mods.txt` if present to prevent conflicts.
- **Adaptive Triggers, RGB Lightbar & Parametric Directional Haptics:**
  - L2 (`Focus`) and R2 (`Shadowstep`) presets (`Off`, `Light`, `Medium`, `Firm`) and `0%–100%` strength sliders, plus `Auto-Off in Menus`.
  - Full DualSense 48-byte USB Output Report `0x02` (`valid_flag0 = 0x0C` for triggers, `valid_flag1 = 0x04` for RGB Lightbar), supporting `Off` (`0x05`), `Feedback` (`0x21`), and `Vibration` (`0x26`, 8–60 Hz) modes.
  - Timed **Dynamic Combat Trigger Pulses** (melee swings, weapon arts, blocks, parries, hits, damage, finishers, landings, blood drinking, claw slides) and **Dynamic RGB Lightbar States** (rest, combat, focus, drink blood, low health, parry/damage flashes).
  - **Parametric Directional Stereo Haptics Engine** (`48 kHz`, 4-channel `s16le` via native `pw-cat` pinned to `DualSense Direct`, `FL=0/FR=0`, `RL/RR` with 30% far-grip bleed for `L`/`R` panning) covering **40 events** across 4 collapsible groups (**Combat**, **Movement & Traversal**, **Abilities & Weapons**, **Ambient, Environment & UI**), each with a toggle, strength slider, and live **Test** button.

## Prerequisites

- Linux with Rust toolchain (`cargo`, `rustc`)
- USB-connected Sony DualSense or DualSense Edge (`/dev/hidraw*` write permission)
- UE4SS installed in `<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/`

## Build & Run

```bash
cargo test
cargo build --release
./target/release/tbod-ds-configurer
```

## Steam Launch Options

1. **Beginning** (alongside other `KEY=VALUE` environment variables, required for UE4SS):
   ```
   WINEDLLOVERRIDES="dwmapi=n,b"
   ```
2. **Middle** (after all `KEY=VALUE` options and before `%command%`, optional for triggers):
   ```
   tbod-ds-wrap
   ```
3. **Full example:**
   ```
   WINEDLLOVERRIDES="dwmapi=n,b" PROTON_USE_PIPEWIRE=0 game-performance tbod-ds-wrap %command%
   ```

## Rollback / Uninstall

1. Open `<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/Mods/mods.txt` and set `TbodDsConfigurer : 0` (or remove the line).
2. Optionally delete `<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/Mods/TbodDsConfigurer/` and `~/.config/tbod-ds-configurer/`.

## Controller Icons

- Official PlayStation 5 DualSense button and stick glyphs are loaded automatically at runtime from your local Steam installation (`~/.local/share/Steam/controller_base/images/api/dark/`, `~/.steam/steam/controller_base/images/api/dark/`, or Flatpak Steam) and are **not** redistributed in this repository.
- If Steam's local glyph directory is not found, the UI falls back to clean dark-charcoal vector icons.

## License

MIT

## Phase 2: Event-Driven DualSense Haptics & Context-Aware Triggers

- **Daemon mode (`tbod-ds-configurer --daemon`)**: Tails `Mods/TbodDsConfigurer/events.log` (5 ms poll, truncation-safe), reloads `~/.config/tbod-ds-configurer/config.json` on mtime change, synthesizes 13 distinct 48 kHz 4-channel (`FL=0, FR=0, RL/RR`) haptic waveforms mixed via `pw-cat` to the DualSense `Direct` PipeWire sink, and dynamically adjusts L2/R2 adaptive triggers on `menu_open`/`menu_close` and `focus_enter`/`focus_exit`.
- **UE4SS Lua Event Bridge (`lua/main.lua`)**: Hooks Wwise `PostAkEvent`/`PostEvent` and UE5 gameplay UFunctions with `pcall` guards and per-event cooldowns.
- **Steam Launch Options**:
  ```bash
  WINEDLLOVERRIDES="dwmapi=n,b" PROTON_USE_PIPEWIRE=0 game-performance tbod-ds-wrap %command%
  ```
- **Linux `LD_PRELOAD` HID Guard (`hid_guard/tbod_hid_guard.c` → `~/.local/lib/libtbod_hid_guard.so`)**:
  - Intercepts `write(2)` and `close(2)` in the game/Proton process via `dlsym(RTLD_NEXT, ...)`, caching Sony DualSense (`054C:0CE6` / `054C:0DF2`) `/dev/hidraw*` file descriptors.
  - Strips legacy rumble (`0x01`, `0x02`) and trigger override (`0x04`, `0x08`) flags plus motor bytes (`local[3]`, `local[4]`) from DualSense USB Output Report `0x02` writes without blocking or dropping writes, preventing Wine/Proton from resetting or overriding adaptive triggers.
  - `tbod-ds-wrap` starts `tbod-ds-configurer --daemon` before exporting `LD_PRELOAD` for the game, so the daemon retains unrestricted `/dev/hidraw*` write access.
  - Build & install:
    ```bash
    gcc -shared -fPIC -O2 -Wall -Wextra -o target/release/libtbod_hid_guard.so hid_guard/tbod_hid_guard.c -ldl
    ln -sf "$(pwd)/target/release/libtbod_hid_guard.so" ~/.local/lib/libtbod_hid_guard.so
    ```
