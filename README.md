# Dawnwalker DualSense for Linux (`dawnwalker-dualsense-linux`)

Native **Linux** Sony DualSense & DualSense Edge integration for **The Blood of Dawnwalker** running under Steam/Proton. Provides **4-channel directional USB audio-haptics**, **L2/R2 adaptive triggers** with automatic menu release, **dynamic & animated RGB lightbar**, and a native **3-tab in-game Mod Menu** (`Triggers` | `Haptics` | `Lightbar`), plus an optional desktop GUI configurer.

> **Why Linux-only?**  
> Under Wine/Proton, Windows games cannot natively drive the DualSense's 4-channel USB audio-haptic actuators (`RL`/`RR` rear channels on the `Direct` PipeWire sink) or send full 48-byte USB HID Output Report `0x02` frames without Wine's HID layer resetting or overriding trigger effects. This project bridges UE5/UE4SS gameplay hooks directly to a native Linux Rust daemon using PipeWire (`pw-cat`), `/dev/hidraw*`, and a lightweight `LD_PRELOAD` HID guard.

---

## Features

- **4-Channel Directional Stereo Haptics (`48 kHz`, `s16le`)**
  - Streams directly to the DualSense `Direct` PipeWire sink (`FL=0, FR=0`, `RL`/`RR` rear haptic actuators with 30% far-grip bleed for `L`/`R` directional panning).
  - Synthesizes **40 distinct parametric waveforms** across 4 categories: **Combat**, **Movement & Traversal**, **Abilities & Weapons**, and **Ambient, Environment & UI**.
- **L2 / R2 Adaptive Triggers + Auto-Off in Menus**
  - Configurable **L2 (Focus)** and **R2 (Shadowstep)** resistance presets (`Off`, `Light`, `Medium`, `Firm`) and `0%–100%` strength sliders.
  - **Dynamic Combat Trigger Pulses** on melee swings, parries, blocks, finishers, landings, blood drinking, and claw slides.
  - **Auto-Off in Menus**: automatically relaxes trigger resistance on game boot, pause (`SetGamePaused`), and menu screens, and re-engages on gameplay spawn (`ClientRestart`).
- **Dynamic & Animated RGB Lightbar**
  - Context-aware game states (Rest, Combat, Focus, Drink Blood, Low Health, Parry/Damage flashes) or locked colors (`Blue`, `Red`, `Purple`, `Green`, `Gold`, `Cyan`, `White`).
  - Animation modes: `Solid`, `Breathing`, `Fast Pulse`, and `Rainbow` with `0%–100%` brightness control.
- **Native 3-Tab In-Game Mod Menu (`Mod Settings → DualSense`)**
  - Built on **ModCore Settings** (`menu_contributions` + `settings_api`) with three tabs: **Triggers**, **Haptics**, and **Lightbar**.
  - Changes apply live in-game without restarting and persist to `config.ini`.
- **Optional Desktop Configurer (`tbod-ds-configurer`)**
  - Standalone `eframe`/`egui` GUI for testing all 40 haptic waveforms, previewing trigger presets, and one-click UE4SS mod installation.
- **`LD_PRELOAD` HID Guard (`libtbod_hid_guard.so`)**
  - Strips legacy rumble (`0x01`, `0x02`) and trigger override (`0x04`, `0x08`) flags from Wine/Proton's `/dev/hidraw*` writes so Proton never clobbers your adaptive triggers or lightbar.
- **Touchpad Double-Tap Exploration Ping (`src/touchpad.rs`)**
  - Read-only `/dev/hidraw*` DualSense touchpad listener that detects double-taps and emits `tp_ping_objective` events to `tp_commands.log` for **Dawnwalker Immersive HUD** Exploration Ping.

---

## Screenshots

<p align="center">
  <img src="docs/screenshots/mod-menu-modules.jpg" alt="In-game Mod Menu showing DualSense module" width="760" />
</p>

<p align="center">
  <img src="docs/screenshots/adaptive-triggers-settings.jpg" alt="In-game Adaptive Triggers settings" width="540" />
  <img src="docs/screenshots/ps5-dualsense.png" alt="DualSense controller diagram" width="280" />
</p>

---

## Architecture

```mermaid
flowchart LR
    Game["Dawnwalker (Steam / Proton)<br/>+ UE4SS Lua (TbodDsConfigurer)"]
    DMM["In-Game Mod Menu<br/>(ModCore Settings / config.ini)"]
    Log["ue4ss/Mods/TbodDsConfigurer/events.log"]
    Daemon["tbod-ds-configurer --daemon<br/>(Rust, 5ms tail + mtime reload)"]
    PW["PipeWire 4ch Sink<br/>(pw-cat: FL=0, FR=0, RL/RR)"]
    HID["/dev/hidraw*<br/>(48-byte USB Report 0x02)"]
    Guard["libtbod_hid_guard.so<br/>(LD_PRELOAD on Proton)"]
    DS["Sony DualSense (USB)"]

    DMM -->|Settings.subscribe| Game
    Game -->|Gameplay, Combat, Pause, Config| Log
    Log --> Daemon
    Daemon -->|48kHz s16le Haptics| PW --> DS
    Daemon -->|Adaptive Triggers + RGB Lightbar| HID --> DS
    Game -.->|Filtered by| Guard -.-> HID
```

---

## Requirements

- **OS:** Linux (tested on Arch/CachyOS with PipeWire)
- **Controller:** Sony DualSense (`054C:0CE6`) or DualSense Edge (`054C:0DF2`) connected via **USB**
- **Audio:** PipeWire (`pw-cat`, `pactl`, `amixer`)
- **Build tools:** Rust toolchain (`cargo`, `rustc`), `gcc` (for `libtbod_hid_guard.so`)
- **Game Mods:**
  - [UE4SS](https://github.com/UE4SS-RE/RE-UE4SS) installed in `<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/`
  - **Dawnwalker Mod Menu** & **ModCore Settings** (for the in-game `Mod Settings → DualSense` UI)

---

## Installation

### 1. Clone & Build

```bash
git clone https://github.com/axellageraldinc/dawnwalker-dualsense-linux.git
cd dawnwalker-dualsense-linux

# Build the Rust binary (GUI + --daemon)
cargo test
cargo build --release

# Build the LD_PRELOAD HID guard
gcc -shared -fPIC -O2 -Wall -Wextra \
  -o target/release/libtbod_hid_guard.so \
  hid_guard/tbod_hid_guard.c -ldl
```

### 2. Install Binary, Wrapper & HID Guard

```bash
mkdir -p ~/.local/bin ~/.local/lib
cp target/release/tbod-ds-configurer ~/.local/bin/
cp scripts/tbod-ds-wrap ~/.local/bin/
chmod +x ~/.local/bin/tbod-ds-wrap
cp target/release/libtbod_hid_guard.so ~/.local/lib/
```

Ensure `~/.local/bin` is in your `PATH` (or reference `~/.local/bin/tbod-ds-wrap` directly in Steam Launch Options).

### 3. Install the UE4SS Mod (`TbodDsConfigurer`)

**Option A — Using the GUI:**
Run `tbod-ds-configurer`, verify the detected **Game Directory** (or set `TBOD_GAME_DIR`), and click **Install / Update UE4SS Mod**.

**Option B — Manual install:**
```bash
MOD_DIR="<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/Mods/TbodDsConfigurer"
mkdir -p "$MOD_DIR/Scripts/vendor"
cp mod/mod.json mod/config.ini "$MOD_DIR/"
cp lua/main.lua lua/dmm_hooks.lua "$MOD_DIR/Scripts/"
cp lua/vendor/*.lua "$MOD_DIR/Scripts/vendor/"
```
Add `TbodDsConfigurer : 1` to `<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/Mods/mods.txt`.

### 4. Enable `HookProcessConsoleExec` in `UE4SS-settings.ini`

Open `<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/UE4SS-settings.ini` and set:
```ini
HookProcessConsoleExec = 1
```

### 5. Set Steam Launch Options

Right-click **The Blood of Dawnwalker** in Steam → **Properties** → **General** → **Launch Options**:

```bash
WINEDLLOVERRIDES="dwmapi=n,b" PROTON_USE_PIPEWIRE=0 tbod-ds-wrap %command%
```

- `WINEDLLOVERRIDES="dwmapi=n,b"` loads UE4SS.
- `PROTON_USE_PIPEWIRE=0` prevents Proton from hijacking the DualSense audio sink.
- `tbod-ds-wrap` starts `tbod-ds-configurer --daemon` before applying `LD_PRELOAD=~/.local/lib/libtbod_hid_guard.so` to the game process, then cleanly shuts down the daemon when the game exits.

---

## Troubleshooting

### DualSense 4-Channel Direct Sink Volume
The daemon automatically runs `amixer -c Controller sset PCM 100% unmute` and `pactl set-sink-volume ... 100%`, but if haptics feel weak or silent:
1. Verify the `Direct` sink exists:
   ```bash
   pactl list short sinks | grep DualSense
   ```
   You should see `alsa_output.usb-Sony_Interactive_Entertainment_DualSense_Wireless_Controller-00.Direct__Direct__sink`.
2. Ensure its volume is **100%** and not muted:
   ```bash
   pactl set-sink-volume alsa_output.usb-Sony_Interactive_Entertainment_DualSense_Wireless_Controller-00.Direct__Direct__sink 100%
   pactl set-sink-mute alsa_output.usb-Sony_Interactive_Entertainment_DualSense_Wireless_Controller-00.Direct__Direct__sink 0
   ```

### Using a Headset Plugged into the DualSense (Front L/R vs Rear L/R)
On the DualSense USB 4-channel audio device, **Front L/R (`FL`/`FR`)** drive the 3.5 mm headphone jack while **Rear L/R (`RL`/`RR`)** drive the haptic voice-coil actuators. The daemon always outputs silence (`0`) on `FL`/`FR` and sends haptics exclusively to `RL`/`RR`. Keep the PipeWire sink at `100%` so `RL`/`RR` haptics remain at full dynamic range, and adjust your in-game or desktop headphone volume separately if using the controller jack.

### `/dev/hidraw*` Permissions (udev Rule)
If adaptive triggers or the RGB lightbar do not respond, your user may lack write permission on `/dev/hidraw*`. Create `/etc/udev/rules.d/70-dualsense.rules`:
```udev
# Sony DualSense (USB)
KERNEL=="hidraw*", ATTRS{idVendor}=="054c", ATTRS{idProduct}=="0ce6", MODE="0660", TAG+="uaccess"
# Sony DualSense Edge (USB)
KERNEL=="hidraw*", ATTRS{idVendor}=="054c", ATTRS{idProduct}=="0df2", MODE="0660", TAG+="uaccess"
```
Reload udev rules and replug the controller:
```bash
sudo udevadm control --reload-rules && sudo udevadm trigger
```

---

## Rollback / Uninstall

1. Set `TbodDsConfigurer : 0` (or remove the line) in `<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/Mods/mods.txt`.
2. Optionally delete `<GameDir>/Dawnwalker/Binaries/Win64/ue4ss/Mods/TbodDsConfigurer/`, `~/.local/bin/tbod-ds-configurer`, `~/.local/bin/tbod-ds-wrap`, `~/.local/lib/libtbod_hid_guard.so`, and `~/.config/tbod-ds-configurer/`.

---

## Credits & Attribution

- PS5 DualSense controller illustration: <a href="https://www.vecteezy.com/vector-art/50576363-game-console-white">game-console-white Vectors by Vecteezy</a>

---

## License

[MIT](LICENSE)
