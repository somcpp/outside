<img src="assets/icon.png" width="88" alt="">

# Outside

Brings the weather outside onto your Windows desktop. When it snows in your city, soft snow falls over your screen and settles on your windows. It stays faint while you work and picks up a little when you step away.

![Rendered scenes: a snowy night with snow on a window, frost at the edges and a snowman on the taskbar, then rain, spring petals at sunset, and fireflies at night](assets/preview.png)

*These are scenes rendered by the app, with a stand-in window.*

## Install

1. Download **[Outside-Setup.exe](https://github.com/somcpp/outside/releases/latest/download/Outside-Setup.exe)**.
2. Double-click it. That is all: it installs, adds itself to the Start menu and starts. It does not need administrator rights.
3. Right-click the Outside icon beside the clock and choose **Set your city…** to get your real weather.

The file is not code-signed, so Windows SmartScreen may warn you the first time. Choose **More info**, then **Run anyway**, or build it yourself with the steps below.

To remove it, open **Settings > Apps > Installed apps**, find Outside and choose **Uninstall**. Your own wallpaper comes back.

It is made for 64-bit Windows 11, which is the only version it has been tested on. It draws on the main screen only.

## What it does

- **Real weather:** snow, rain, storms, fog, cloud and wind for your city. You can also pick any weather yourself.
- **Snow that lands:** it settles on top of windows and the taskbar, shakes off when you move a window, and falls when you close it.
- **Seasons:** petals in spring, fireflies on summer nights, leaves in autumn, and light snow on dry winter days.
- **Snowballs:** press on the snowy taskbar and drag to roll one, lift it, and let go to throw it. Stack three to make a snowman.
- **Wallpaper that follows the sky:** a painted valley that changes with the sun, moon, season and weather. This is on at first. If you or another app choose a different wallpaper, Outside leaves it alone.
- **Stays out of the way:** clicks go straight through it. It hides during full-screen games and videos, with battery saver on, and below 20% battery.

## Controls

Everything is in the menu of the tray icon.

| To | Do this |
|---|---|
| Pause or resume | Press Ctrl+Alt+O |
| Make it softer or stronger | **Intensity**: Whisper, Soft (the default), Full or Blizzard |
| Choose the weather yourself | **Weather** |
| Turn off snowballs | Untick **Snowballs** |
| Keep your own wallpaper | Untick **Wallpaper follows the sky** |
| Keep it out of screenshots and calls | Tick **Hide from screenshots and screen sharing** |
| Start it with Windows | Tick **Start with Windows** (off at first) |

To use your own pictures, put them in `%APPDATA%\Outside\wallpapers`. Name them after the weather (`clear`, `cloudy`, `fog`, `rain`, `storm`, `snow`), the time (`day`, `dusk`, `night`) or both, such as `snow-night.jpg`.

## Light on resources

It is one exe of about 0.7 MB, written in Rust and drawn by the graphics card. On the laptop it was built on, it used about 13 MB of private memory, 0.5 to 1.4% of one CPU core and about 2% of the GPU.

## Privacy

Outside goes online only for the weather, and only after you set a city. It sends the city name you type, and then its coordinates rounded to about a kilometre, to [Open-Meteo](https://open-meteo.com). It needs no account and has no tracking. Settings are kept in `%APPDATA%\Outside\settings.txt`.

## Build it

Install [Rust](https://rustup.rs), then:

```
git clone https://github.com/somcpp/outside
cd outside
cargo build --release
```

The app is then at `target\release\outside.exe`. It is built with the `stable-x86_64-pc-windows-gnu` toolchain, which does not need Visual Studio. The installer is the same file: rename it to `Outside-Setup.exe` and it installs itself.

| File | What is in it |
|---|---|
| `src/main.rs` | Overlay window, tray menu, settings and main loop |
| `src/sim.rs` | Snow, rain, leaves, snowballs and snowmen, with tests |
| `src/gpu.rs`, `src/shader.hlsl` | Direct3D 11 drawing |
| `src/sky.rs` | Weather, sun, moon and seasons, with tests |
| `src/paint.rs` | Paints the wallpaper |
| `src/wall.rs` | Sets the wallpaper and puts yours back |
| `src/setup.rs` | One-click install and uninstall |

## Credits

Weather data by [Open-Meteo.com](https://open-meteo.com), under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## License

[MIT](LICENSE)
