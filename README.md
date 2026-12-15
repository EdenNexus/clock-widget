# clock_widget

A glass-look desktop dashboard for Windows, written in Rust. It sits on your desktop layer (behind your windows) and shows clocks, a calendar, weather, what is playing, system stats and, if you want them, your servers and websites. One small program, no installer, nothing in the cloud.

![The dashboard](docs/screenshot.png)

> **Status: v1.0, Windows 10/11 only.** It is a personal tool made public. It works well for its author; expect rough edges on other setups.

## Cards

Every card can be switched off, moved, or left out of the layout.

| Card | What it shows |
|---|---|
| Clocks | A large analog clock plus any number of other time zones (Berlin and London by default) |
| Calendar | The current month, week start configurable |
| Weather | Current conditions, high / low, feels like, humidity, wind, an hourly curve (open-meteo.com, no account). Your location is found from your IP address the first time, or set it yourself. |
| Sunrise and sunset | Daylight bar for today |
| Music | What is playing in any app (Windows media controls) with play / pause / next |
| Sound and brightness | Sliders for the volume and the screen brightness |
| Battery, Wi-Fi, Network | Charge and time left, network name and signal, live up / down speed |
| Devices | Bluetooth battery levels and USB drives |
| Disks | Free space per drive |
| Top processes | The busiest programs right now |
| Clipboard | The last few things you copied, click to copy again |
| Screen time | Time per program today (kept in `screentime.json` on your PC, never sent anywhere) |
| Quick launch | Round buttons that start anything you list |
| Servers and Sites | Up / down checks: TCP ports for servers, HTTP for websites (with the days left on the TLS certificate) |
| Bots | Which systemd services are running on a Linux server, over `ssh` |
| Crypto | BTC / ETH (or your own coins) from Binance, with CoinGecko as a fallback. Off by default. |
| Verse of the day | A Bible verse of the day in English or Malayalam from the MAC (Mad About Christ) API, with an English / Malayalam switch. Point it at any other JSON API with `verse.api_url`, or switch the card off. |

Cards with nothing to show (no servers, no sites, no bots, no launchers) stay hidden until you configure them. Text in Malayalam and other Indic scripts renders correctly.

## Use

Download or build `clock_widget.exe` and run it. Drag any card to move the whole dashboard (the position is saved), right-click a card to close the program. Only one copy runs at a time; a crash is written to `error.log`.

To start it with Windows, put a shortcut to the exe in `shell:startup`.

```
clock_widget.exe                       the dashboard
clock_widget.exe --snapshot out.png    draw one frame to a PNG and exit (--wait 8 = seconds to let data arrive)
clock_widget.exe --bench               time a full repaint (writes bench.txt)
```

## Setup

On first start the program writes `widget_config.json` next to itself. Edit it and restart. Anything you leave out falls back to the built-in defaults in [`src/default_config.json`](src/default_config.json), which lists every option. All visible text is in `widget_strings.json`.

Examples:

```jsonc
{
  "cards": { "clipboard": false, "screen_time": false, "crypto": true },
  "weather": { "city": "London", "latitude": 51.5074, "longitude": -0.1278 },
  "clocks": [
    { "label": "", "timezone": null, "size": 225 },
    { "label": "TOKYO", "timezone": "Asia/Tokyo" }
  ],
  "quick_launch": [
    { "label": "Notepad", "glyph": "NP", "command": ["notepad.exe"], "cwd": null, "console": false }
  ],
  "servers": { "checks": [
    { "name": "my-vps", "type": "tcp", "host": "203.0.113.10", "port": 22 },
    { "name": "my site", "type": "http", "url": "https://example.org/" }
  ] },
  "bots": { "ssh_host": "my-vps", "items": [ { "name": "Worker", "service": "my-worker" } ] },
  "verse": { "api_url": "https://example.org/api/{lang}/votd.json", "language": "en" }
}
```

Notes:
- Lists (clocks, quick launch, checks) replace the default list rather than adding to it.
- **Bots** runs `ssh <ssh_host> systemctl ...` with your own SSH key (key login only, read-only, service names only). `ssh_host` is an alias from your `~/.ssh/config`.
- **Verse** defaults to `https://mac.edennexus.in/api/{lang}/votd.json`. A different API must return JSON with `text` and `reference` fields (`{lang}` is replaced by `en` or `ml`). Optional `image`, `source` and `telegram` fields are used when present.
- To use a different folder for the config and caches set the `CLOCK_HOME` environment variable.

## Privacy

Network traffic: weather (api.open-meteo.com), your approximate location once (ipwho.is, only if you did not set one), crypto prices if that card is on, the verse of the day (mac.edennexus.in, unless you change or turn off the card) and the server checks you configure. Nothing else leaves the PC. Clipboard history is kept in memory only. Screen time (program names and window titles) is saved locally in `screentime.json`; switch the card off in the config if you do not want that.

## Build

Requires Windows and the [Rust toolchain](https://rustup.rs) (MSVC target).

```powershell
cargo build --release          # 1 to 6 minutes the first time
cargo test --release           # checks the layout against fixed positions
```

The program expects `devices_info.ps1` (Bluetooth battery and USB drives, run once a minute) and `widget_strings.json` next to the exe or in the project folder; the Wi-Fi card calls `netsh` and the Bots card calls `ssh`.

## Source

| file | what |
|---|---|
| `src/config.rs` | the setup file: load, merge with defaults, save |
| `src/core.rs` | every data source, one thread each (weather, CPU and RAM, media, volume, Wi-Fi, servers, bots, ...) |
| `src/gfx.rs` | shapes, text with real shaping, the frosted-glass look |
| `src/cards.rs` | what each card draws and how it reacts to the mouse |
| `src/ui.rs` | the layout, the layered window, dragging, staying on the desktop layer |
| `src/main.rs` | entry point, snapshot and bench modes |
| `tests/fixture/` | a placeholder config used by the layout test |

Built with [tiny-skia](https://github.com/RazrFalcon/tiny-skia), [cosmic-text](https://github.com/pop-os/cosmic-text), [chrono](https://github.com/chronotope/chrono), [ureq](https://github.com/algesten/ureq) and the `windows` crates.

## License

[MIT](LICENSE).
