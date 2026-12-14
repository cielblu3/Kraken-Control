# Kraken Control

> [!IMPORTANT]
> **This README was written entirely by AI.** The program, its tests and its logo were made by AI as well (Claude, by Anthropic), directed and tried on a real cooler by the owner of this repository.

A small, unofficial replacement for NZXT CAM on Windows, for the **NZXT Kraken Elite V2** (Kraken Elite 2024, USB `1e71:3012`).
It shows GIFs and images on the pump's screen and controls pump speed, fan speed and RGB lighting.

![Main window with a GIF preview, a pump curve and a fan curve](screenshots/main.png)

## Features

- **LCD screen:** show a GIF, an image or the liquid temperature, with brightness and rotation.
- **Visible area:** choose which part of a picture the round screen shows.
- **Pump and fans:** Quiet, Balanced and Performance presets, a fixed speed, or a curve you shape yourself.
- **CPU or liquid temperature:** chosen separately for the pump and the fans. CPU curves go up to 100 °C.
- **RGB lighting:** solid, breathing, fade and rainbow for the pump ring and the fans connected to the pump.
- **Runs in the background:** starts with Windows if you like, with or without a tray icon.
- **Light:** 3 to 5 MB of memory in the background, measured in demo mode.
- **No account:** the app makes no network connections.

| Choosing the visible area | Lighting |
|---|---|
| ![A circle marks the part of the picture the screen shows](screenshots/visible-area.png) | ![Lighting effects, speed and brightness](screenshots/lighting.png) |

The screenshots show the built-in demo mode, which simulates a cooler.

## Install

1. Quit NZXT CAM from its tray icon and turn off its start with Windows. Both programs cannot control the cooler at once.
2. Download `KrakenControlSetup.exe` from this repository's **Releases** page and run it.

It needs 64-bit Windows 10 or 11 and installs to `C:\Program Files\Kraken Control`. The setup is not signed, so Windows may warn about an unknown publisher.
Remove the app under Windows Settings, Apps.

**Read the CPU temperature** in the setup adds the [PawnIO](https://pawnio.eu) driver and a small Windows service. Without it, speeds follow the liquid temperature.
Uninstalling leaves PawnIO in place, because other programs may use it.

## Good to know

- Only the Kraken Elite V2 is supported. It was confirmed working on one real cooler, with firmware 1.2.0.
- On first start the app applies the Balanced curves to the pump and fans. The screen and lights stay as they are until you change them.
- CPU curves and moving light effects need the app running. When it closes, the cooler follows its liquid temperature by itself.
- From 59 °C liquid the pump and fans run at 100 %, whatever the curve says. The pump never goes below 20 %.
- The screen has 24 MB of memory. Long GIFs are reduced in colours or frames to fit.
- Screen readers cannot read the window.
- If something does not work, press **Copy diagnostic report** at the bottom of the window. Settings and the log are in `%APPDATA%\KrakenControl`.
- `KrakenControl.exe --demo` runs the app with a simulated cooler.

## Build

The app is written in Rust without any outside crates. With Rust for the target `x86_64-pc-windows-gnu`:

```powershell
.\build.ps1         # builds both programs into dist\
.\build.ps1 -Test   # runs the tests against the simulated cooler
```

## Credits

NZXT publishes no protocol documentation. The protocol facts used here were worked out by
[liquidctl](https://github.com/liquidctl/liquidctl), [OpenKraken](https://github.com/davidboulay/OpenKraken),
[OpenRGB](https://openrgb.org) and [sanshoku](https://github.com/ushineko/sanshoku).
The CPU temperature decoding follows [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) and the Linux k10temp driver.

## License

Kraken Control is under the [MIT license](LICENSE). The PawnIO files in `pawnio\` are not:
the driver setup is GPL-2.0 and the two modules are LGPL-2.1. See [pawnio/THIRD-PARTY.txt](pawnio/THIRD-PARTY.txt).

Not affiliated with or endorsed by NZXT. NZXT, Kraken and CAM are names of their owner. Use at your own risk.