# Halcyon Control

> [!IMPORTANT]
> **This README was written entirely by AI.** The program, its tests and its logo were made by AI as well (Claude, by Anthropic), directed and tried on a real cooler by the owner of this repository.

One small, unofficial app for Windows in place of the makers' own: it runs PC coolers, their screens, fans and RGB lighting, whoever made them. It was called **Kraken Control** before version 4.0.

| | Devices | Tried by us |
|---|---|---|
| **Coolers** | NZXT Kraken Elite V2 (Kraken Elite 2024): pump, fans, lights and screen | Yes |
| | DeepCool LT360 Vision: screen | Reported working |
| | Corsair Commander Core and ST (iCUE Elite coolers): pump and fans | No |
| | NZXT Kraken X42 to X73, Z53 to Z73, 2023, Elite 2023 and Plus 2024: pump and fans | No |
| **Fan hubs** | Lian Li UNI FAN hubs: fans and lights | Yes, SL-INF |
| | Corsair Commander Core XT: fans | No |
| **Lights** | Keychron QMK keyboards, Sapphire NITRO+ RX 9070 XT, Corsair Vengeance RGB DDR5 | Yes |
| | About 1,200 USB devices of about 90 makers, with OpenRGB's drivers | No |
| | Any device for Windows Dynamic Lighting (the HID LampArray standard) | No |
| **Sound** | Switching to a Razer Barracuda X | Yes |

A driver nobody has tried says **Not Tested Yet** on the **Devices** page, and the app leaves the device alone until you turn it on there. Please report how yours does.

![The Home page: the screen's preview, temperatures, load and speeds with a graph of the last minute](screenshots/main.png)

## Features

- **Only the pages your devices need, in a sidebar:** **Home** shows the screen or the lights, and all readings with a graph of the last minute; **Screen**, **Cooling** and **Lighting** set them up; **Audio** sends the sound to a headset; **Devices** lists what is connected, marks what is new and is where you turn it on; **Settings** has the app's options and the screen schedule. At the lower end of the sidebar is the number of devices running; rest the mouse on it to see their names. The profiles are one click away under them.
- **Only connected devices are shown:** a device appears when it is plugged in and goes when it is unplugged.
- **Gallery:** the GIFs, images, videos, web pages and LCD Designer layouts you used before stay on the **Screen** page with a small picture. Click one to put it on the screen.
- **LCD screen** (Kraken Elite V2 and LT360 Vision): show a GIF, an image, a video, the liquid temperature, or the CPU and GPU temperatures, with brightness and rotation.
- **Position and Size:** drag the picture to where you want it on the screen and make it larger or smaller, down to a quarter of its whole size.
- **Videos:** H.264 MP4 files (and MOV, MKV, WMV and AVI that Windows can play) are read with Windows' own Media Foundation, loaded only when a video is opened. The first 45 seconds are used, at up to 20 frames a second.
- **Overlay:** draw the CPU and GPU temperatures over a GIF or image, updated live.
- **Profiles:** save the pump, fans, lighting and screen under a name, and switch between them from the window or the tray.
- **Switch with apps:** switch to a profile or a picture while a game or app runs, and back when it closes.
- **LCD Designer:** design your own screen without internet: readings (CPU, GPU, liquid, pump, fans, RAM) as a number or a gauge (arc, ring, half circle or bar), smooth scrolling graphs, text in any installed font (Yuji Syuku comes with the app), a clock, shapes, icons and pictures over a color, gradient, image, GIF, video or slideshow, then press **Show on Screen**. Drag elements onto the screen and resize them by eight handles; your layouts and the starters are shown as small pictures. Layers with names and groups, undo, multi-select, alignment, snapping, zoom, color themes, warning colors and °C or °F; every element can have a shadow, glow, blend, animation, and show only while a reading is above or below a value. Layouts fit any screen size and shape, round or wide; ten starter layouts are built in, profiles remember them, and they can be exported with their pictures as one `.zip`.
- **Web pages:** show a page made for NZXT CAM's web integration, such as a design from [NZXT-ESC](https://nzxt-esc.com), with live CPU, RAM and liquid readings. Experimental, see below.
- **Lian Li fans:** if your fans are on a Lian Li UNI FAN hub (UNI HUB SL, AL, SL-INF or their V2, USB `0cf2:a100` to `a105`) instead of the cooler, check **Run the Fans From This Hub** on the **Devices** page. The fan curve and the fans' lighting then drive the hub; the pump stays on the cooler.
- **Pump and fans:** Silent, Balanced and Performance presets, a fixed speed, or a curve you shape yourself. Both curves are in one graph: drag a point to move it, double-click to add one, right-click to remove one. The highest point is the fastest the pump or fans run; **Fixed** has its own speed slider. Both still run at 100% once the liquid reaches 59 °C, for safety.
- **Curves follow the CPU, GPU or liquid temperature,** chosen separately for the pump and the fans. CPU and GPU curves go up to 100 °C.
- **Tray panel:** click the tray icon for temperatures, speeds, the profile, the cooling preset and a switch for the screen.
- **Advanced lighting:** pick the pump ring or the fans, and the page lists the effects it can do, with a moving preview of its LEDs. Five speeds, a direction, and up to six colors.
  - Pump ring and fans on the Kraken: solid, breathing, fade, rainbow, spectrum wave, marquee, alternating, candle and starry night.
  - Fans on a Lian Li hub: the hub's own effects, such as meteor, tide, runway, neon and tunnel, as far as the hub has them. The inner and outer rings can differ.
  - Keychron keyboards with QMK, by cable or 2.4 GHz receiver: the simple effects and 14 the keyboard runs itself, such as pinwheel, raindrops, typing heatmap and splash.
  - Sapphire NITRO+ RX 9070 XT: one color for the whole card with the simple effects, spectrum cycle, and External Source, which follows the card's RGB input.
  - Razer, Corsair and NZXT lighting devices, new and not tested yet, see below: the same effects as the Kraken's lights.
  - Everywhere: **Temperature Color**, from blue to red with the CPU, GPU or liquid temperature, and **Custom Paint**, a color for each LED.
- **Headset sound:** a Razer Barracuda X becomes the default sound device when it turns on, and the one before comes back when it turns off. For the 2.4 GHz USB receivers `1532:054e`, confirmed on a real headset, and `1532:0550`, not tested yet. Off until you check it on the **Audio** page.
- **Runs in the background:** starts with Windows if you like, with or without a tray icon.
- **Screen schedule:** dim the screen or turn it off at night, or turn it off when the PC is idle.
- **Update check:** once a day, the app asks GitHub whether a newer version is out and offers to open its download page. It can be turned off in Settings.
- **Light:** in the background, about 5 to 15 MB of memory with a GIF, image or video on the screen, the liquid temperature or nothing, and about 30 to 40 MB with an LCD Designer layout. Only web pages need Microsoft Edge WebView2, which brings it to about 110 to 120 MB while one is shown. Measured in demo mode (private memory of the app and its WebView2 processes), version 3.1.0.
- **No account:** the only connection the app makes of its own is the update check, which sends nothing but its version. A web page you choose loads from the internet.

![The LCD Designer: saved layouts at the left, the screen in the middle, settings of the chosen gauge at the right](screenshots/designer.png)

| Screen | Cooling |
|---|---|
| ![The gallery of pictures, layouts and web pages](screenshots/screen.png) | ![The pump and fan curves in one graph](screenshots/cooling.png) |
| **Lighting, pump ring** | **Lighting, fans on a Lian Li hub** |
| ![A spectrum wave on the pump ring, with speed, direction and brightness](screenshots/lighting.png) | ![The hub's effects, with a preview of one group of fans](screenshots/lighting-fans.png) |
| **Settings** | **Tray panel** |
| ![The app's options and the connected devices](screenshots/settings.png) | ![Temperatures, speeds, profile and preset](screenshots/tray.png) |

The screenshots show the built-in demo mode, which simulates a cooler.

## Install

1. Quit the maker's program, such as NZXT CAM or Corsair iCUE, from its tray icon and turn off its start with Windows. Two programs cannot control a cooler at once.
2. Download `HalcyonControlSetup.exe` from this repository's **Releases** page and run it.

It needs 64-bit Windows 10 or 11 and installs to `C:\Program Files\Halcyon Control`. The setup is not signed, so Windows may warn about an unknown publisher.
Remove the app under Windows Settings, Apps.

**Coming from Kraken Control:** the setup removes it and its service, and Halcyon Control copies your settings, profiles and layouts when it first starts. Pin it to the taskbar again if you had it there. The old settings stay in `%APPDATA%\KrakenControl`. To go back, uninstall Halcyon Control first, then install the older version.

**Add the Halcyon Control Service** in the setup adds the [PawnIO](https://pawnio.eu) driver and a small Windows service. It reads the CPU temperature, and while the app is closed it runs the cooler with your saved settings: from startup, at the sign-in screen and after quitting. Opening the app takes over at once. Without the service, speeds follow the liquid temperature and nothing runs the cooler until the app starts.
Uninstalling leaves PawnIO in place, because other programs may use it.

> [!WARNING]
> **Antivirus warnings.** Windows Defender and some engines on VirusTotal (for example CrowdStrike, Elastic, SecureAge, SentinelOne and Symantec) may flag `HalcyonControlSetup.exe` as a trojan or as suspicious. These come from machine-learning and heuristic guesses, not from a match with known malware, and we believe they are false positives. The app looks unusual to those models because:
> - it is new and **not code-signed**, so Windows has no reputation for it;
> - the setup carries the other programs inside it and installs the **PawnIO driver** to read the CPU temperature and to reach the lights on Corsair memory;
> - it **starts with Windows** and keeps running in the background;
> - it talks to **USB hardware directly**.
>
> The full source is in this repository, so you can read it or build the app yourself (see [Build](#build)) instead of trusting the download. If your antivirus blocks it, you can report a false positive to the vendor, for example to Microsoft at [microsoft.com/wdsi/filesubmission](https://www.microsoft.com/wdsi/filesubmission).

## Good to know

- The Kraken Elite V2 was confirmed working on one real cooler, with firmware 1.2.0. The DeepCool LT360 Vision's screen and Lian Li UNI FAN hubs were each confirmed on one real device, see below.
- On first start the app applies the Balanced curves to the pump and fans. The screen and lights stay as they are until you change them.
- CPU and GPU curves and moving light effects need the app or its service running. When it closes, a cooler that can follows its liquid temperature by itself.
- From 59 °C liquid the pump and fans run at 100 %, whatever the curve says. The pump never goes below 20 %.
- The screen has 24 MB of memory. Long GIFs are reduced in colors or frames to fit.
- **The overlay** sends live pictures to the screen, the same way web pages do (see below), but draws them itself without a browser. It takes about 1 % of one CPU core and 9 MB of memory. When there is no graphics card reading, it shows the liquid temperature in its place.
- **Profiles** keep the pump and fan settings, the lighting, and what the screen shows with its brightness and overlay. Up to 10 profiles and 20 apps. An app's switch lasts while it runs; quitting Halcyon Control while it runs keeps the settings from before.
- **Web pages** use Microsoft Edge WebView2, which is part of Windows 11. It starts only while a web page is chosen and closes completely when you pick something else. While it runs it takes about 100 to 200 MB of memory and well under 1 % of the CPU on an 8-core PC. Pictures go to the screen at the chosen **Frame Rate**, each one confirmed by the cooler.
  On the **Screen** page, **Add GIF, Video or Web Page**, then **Web Page** opens a window where you type the address. Pages with a designer, like NZXT-ESC, are set up in that window; then press **Show on the Screen**. The page gets CPU temperature, load, clock and power, graphics card load, temperature, clock and fan speed, RAM use and liquid temperature. Graphics card power in watts is available on NVIDIA cards. **Frame Rate** (15, 30 or 60 pictures a second) sets how smoothly the page moves; lower uses less CPU and GPU.
  This works on the real cooler. Others found that sending pictures without waiting for the cooler could put it into a recovery mode that only cutting power at the wall undoes; the app always waits and stops after three refused pictures.
- **The LCD Designer** is drawn by the app itself, without WebView2, and so are its layouts on the screen. Press **Open LCD Designer** on the **Screen** page. Nothing is loaded from the internet: the layout in use (`layout.json`), the ones in the gallery (`layouts`) and the pictures you add (copied into `media`) live in `%APPDATA%\HalcyonControl\Designer`. Positions are kept as fractions of the screen and sizes as fractions of its shorter side, so one layout fits the Kraken's round 640 x 640 screen and the LT360 Vision's 854 x 480 alike. **Export** saves the layout alone (`.json`) or with the pictures it uses (`.zip`); **Import** opens either. Layouts are drawn with [tiny-skia](https://github.com/RazrFalcon/tiny-skia), fonts are found with [fontdb](https://github.com/RazrFalcon/fontdb) and read with [ttf-parser](https://github.com/harfbuzz/ttf-parser).
  **Your own pages** get the same readings offline, whether opened with Web Integration or not: `window.halcyonControl.data` holds `{cpu:{temp,load,clock,power}, gpu:{temp,load,clock,power,fan}, liquid, pump, fan, ram:{used,total,load}}` (°C, %, MHz, W, rpm, GB; `null` when unknown), and a `halcyoncontrol-data` event is sent on `window` about once a second. The names from before 4.0, `krakenControl` and `krakencontrol-data`, still work. `window.halcyonControl.width`, `height` and `shape` (`round` or `rect`) tell the screen. Pages made for NZXT CAM still get `window.nzxt.v1.onMonitoringDataUpdate`.
- Screen readers cannot read the window.
- **Settings**, a page of its own, has Start With Windows, Close to Tray, Run as a Service, Show Tray Icon, Check for Updates Daily, Keep a Diagnostic Log, the temperature unit, the night and idle schedule, switching with apps, and Quit. The diagnostic log is on for a new install; turned off, nothing is written and the old log is removed. If something does not work, press **Copy Diagnostic Report** there and include it when you report the problem. Settings and the log are in `%APPDATA%\HalcyonControl`.
- **Lian Li hubs** cannot store a curve, so their fans follow the curve only while the app runs. When it closes, the hub keeps the speed the liquid asked for at that moment. All four ports get the same speed and lighting. The hub plays the lighting effects itself (solid, breathing, fade as its color cycle, rainbow, and more that depend on the hub), so they look a little different from the pump ring and from the preview; the effects beyond those four come from OpenRGB's description of these hubs and are not tried on every hub. Test Lights does not touch them. Close L-Connect first, as both cannot control the hub at once. Unchecking **Run the Fans From This Hub** hands the hub to the motherboard's fan header again.
- **Keychron:** keyboards with QMK firmware and RGB, connected by cable or by their 2.4 GHz receiver (not Bluetooth). Without the cable, the keyboard and its receiver need firmware that passes light commands on, which Keychron's official keyboard firmware may leave out, breathing uses the first color only, and Color Fade takes one step a second to spare the battery. Check **Run the Keyboard's Lights**. The keyboard runs most effects itself; plugged in anew, it has its own lighting until the app sets it again. Custom Paint needs a V1 Max (ANSI, with knob) with firmware that has per-key colors; a single key cannot be turned off, so an unpainted key is white. Close VIA or Keychron Launcher if the lights do not follow. Confirmed on a V1 Max.
- **Sapphire NITRO+ RX 9070 XT:** check **Run the Card's Lights** on the **Devices** page, and close Sapphire TriXX. The app reaches the card's light controller through AMD's driver (PCI id `1002:7550` by `1da2:e489` or `1da2:4892`) and speaks to nothing else on that bus. The card takes one color for all its lights; it runs rainbow and spectrum cycle itself, at its own brightness, and breathing and fade take one step a second. **External Source** hands the lights to whatever is connected to the card's RGB input, such as a cable from the motherboard's RGB header. Confirmed on a real card (`1da2:e489`), except External Source.
- **Razer, Corsair and NZXT lighting devices:** their drivers are ported from OpenRGB and **not tested on real devices yet**. A supported one that is plugged in appears on the **Devices** page; the app opens it only after you check **Run This Device's Lights**. Close Razer Synapse, Corsair iCUE or NZXT CAM first. The app draws the effects, and saves nothing in the device. Of two devices of exactly the same model, only one is lit.
  - Razer: 178 keyboards, mice, laptops and accessories with Chroma, by cable or receiver, not over Bluetooth. Not the Kraken headsets, nor Chroma addressable controllers.
  - Corsair: Lighting Node Core and Pro, Commander Pro, LS100, LT100, Obsidian 1000D and SPEC-OMEGA RGB. They cannot tell how many LEDs are connected, so set that for each channel, also on the Devices page. Without the app they go back to their own lighting after 20 seconds.
  - NZXT: Hue 2, Smart Device V2, RGB & Fan Controller, RGB Controller, and the lights of the Kraken X3. Up to 40 LEDs on a channel. Fans on them are left alone.
- **Corsair Commander Core and ST**, and the **Commander Core XT:** check **Run This Cooler**, or **Run the Fans From This Hub**, on the **Devices** page, after closing iCUE. **Not tested on real devices yet**, only on a simulated one. The device cannot follow a curve it is given, so the app or its service does that; without both, it goes back to the curves iCUE stored in it. All fans get the same speed. The pump never goes below 50 %, and if the cooler stops reporting the liquid's temperature, everything runs at full speed. Its lights are a device of their own in the list.
- **Older Krakens:** check **Run This Cooler** on the **Devices** page, after closing NZXT CAM. **Not tested on real coolers yet**. The app runs the pump and, where the cooler has a fan header, the fans. The cooler stores the curves and follows its liquid by itself, as the Elite V2 does. Screens stay as they are, and lights only work where the Devices page lists them. A Kraken X42 to X72 needs firmware 3 or newer.
- The app runs one cooler at a time. A Kraken Elite V2 needs no turning on; another cooler that you turn on takes its place.
- **ASUS motherboards** with an Aura USB controller (`0b05:18f3`, `1939`, `19af`, `1aa6`, `1bed`): only strips and fans on their addressable RGB headers. The lights on the board itself and 12 V headers are not run. Check **Run This Device's Lights** on the **Devices** page after closing Armoury Crate, and set how many LEDs each header has; a header with 0 is left alone. The app saves nothing on the board. **Known problem:** on a ROG Crosshair X870E Dark Hero, an earlier version of this driver made the board's Polymo panel go dark. Leave the headers off if you want to keep the panel's lighting; if it went dark, uncheck the box, then shut the PC down and start it again.
- **Windows Dynamic Lighting:** devices that follow the HID LampArray standard and that no other driver here knows. **Not tested on real devices yet**. Turn off **Use Dynamic Lighting on My Devices** under Windows Settings, Personalization first, as otherwise Windows sets the colors too. Keyboards are drawn row by row.
- **Everything else with lights on USB** goes through OpenRGB's own drivers, in `LightDrivers.exe`: about 1,200 devices of about 90 makers. They are **not tested with this app yet**. A connected one appears on the **Devices** page, and the app opens it only after you check **Run This Device's Lights**. Close the maker's program and OpenRGB first. Some hubs cannot tell how many LEDs are connected; set the numbers on the device's card. A few devices store each change in memory that wears out, so moving effects stand still on them. Not included: Gigabyte RGB Fusion 2 motherboards, graphics cards other than the Sapphire one, and memory other than Corsair's.
- **Corsair memory with lights** (Vengeance RGB, Dominator RGB): also ported from OpenRGB, and confirmed on real Vengeance RGB DDR5 memory. For now it needs an AMD processor and sticks new enough to show colors without storing them; the app tells if yours are not. It is listed by the part number in the PC's own list. Nothing is asked of the memory until you check **Run This Device's Lights**; the app then says what the sticks are, and lights them once you pick an effect on the **Lighting** page, or at once with **Same Lighting Everywhere**. Close Corsair iCUE and other lighting programs first.
  - The lights are on the bus (SMBus) that also has the chips with the memory's settings. OpenRGB users have [reported](https://gitlab.com/CalcProgrammer1/OpenRGB/-/issues/4934) memory that went missing, trouble starting the PC and, at worst, damaged settings chips after lighting programs used that bus. This app never uses those chips' addresses, looks for light controllers by reading only, and takes turns with other programs, but it cannot rule such trouble out.
  - Only the Halcyon Control Service can reach that bus, through PawnIO, so it has to be installed. It takes nothing but colors from the app, at most ten times a second, and leaves the bus alone while the lights stand still.
  - Memory stays powered while the PC sleeps, and so do its lights. Check **Turn Off While the PC Sleeps** to have the service turn them off just before, and on again afterwards. It works while the app, or the service in its place, runs these lights.
- `HalcyonControl.exe --demo` runs the app with a simulated cooler. Add `--lt360` for a simulated LT360 Vision too, `--no-kraken` to leave the Kraken out, and `--designer` to open the LCD Designer at start.

## DeepCool LT360 Vision

Since 2.6.0 the app also drives the screen of the **DeepCool LT360 Vision** (USB `3633:002e`).
It has been reported working on one real LT360 Vision. Expect problems all the same, and please send the diagnostic report if it does not work.

- The preview in the window takes the LT360 Vision's wide shape when it is the cooler connected. With nothing connected it stays round; with a Kraken too, the **Screen** page has a button for each.
- The screen shows whatever is picked on the **Screen** page, the same as a Kraken would: a GIF or image, a web page, or the temperature. Without a Kraken there is no liquid temperature, so it shows the CPU temperature.
- **Rotation** and **Brightness** work. **Fill**, **Fit** and **Position and Size** work on the wide screen too. Web pages made for the Kraken's round screen are shown whole in the middle. The **LCD Designer** draws at the LT360 Vision's own size, so its layouts fill the wide screen.
- Profiles, switching with apps and the night and idle schedule work for it too. The **Overlay** is drawn on the Kraken's screen only.
- The pump, fans and lighting of the LT360 Vision are connected to the motherboard, not to USB, so this app cannot control them, and says so on the **Cooling** and **Lighting** pages when only an LT360 Vision is connected. Set them in the BIOS or the motherboard's own app.
- The screen keeps no pictures of its own, so the app sends them all the time, up to 30 a second. It has to stay running for the screen to show anything.
- Quit DeepCool's own app first. The screen uses a WinUSB driver; if Windows has none for it, the window says so, and installing DeepCool's app once adds it.
- A Kraken and an LT360 Vision can be used at the same time; both screens then show the same thing.

## Build

The app is written in Rust without any outside crates. With Rust for the target `x86_64-pc-windows-gnu`:

```powershell
.\build.ps1         # builds both programs into dist\
.\build.ps1 -Test   # runs the tests against the simulated cooler
```

## Credits

The makers publish no protocol documentation. The protocol facts used here were worked out by
[liquidctl](https://github.com/liquidctl/liquidctl), [OpenKraken](https://github.com/davidboulay/OpenKraken),
[OpenRGB](https://openrgb.org) and [sanshoku](https://github.com/ushineko/sanshoku).
The commands of the older Krakens come from liquidctl, and those of the Commander Core from liquidctl, [FanControl.CorsairLink](https://github.com/EvanMulawski/FanControl.CorsairLink) and [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub).
Dynamic Lighting follows the HID Usage Tables and Microsoft's [ArduinoHidForWindows](https://github.com/microsoft/ArduinoHidForWindows) example.
The Lian Li hub commands come from [uni-sync](https://github.com/EightB1ts/uni-sync), liquidctl's Lian Li Uni driver and [lian-li-linux](https://github.com/sgtaziz/lian-li-linux).
The commands for ASUS motherboards come from [OpenRGB](https://openrgb.org), and the layout of newer ones from [Coolwave](https://github.com/xnixy/coolwave). The Keychron commands come from [Keychron's QMK firmware](https://github.com/Keychron/qmk_firmware), and those of the Sapphire card from [OpenRGB](https://openrgb.org).
`LightDrivers.exe` holds OpenRGB's own drivers for USB, see `openrgb\README.md`. The other drivers in `src\rgb\` are ports of [OpenRGB](https://openrgb.org)'s (GPL-2.0-or-later), by Adam Honse and the OpenRGB contributors; the Razer one builds on [OpenRazer](https://openrazer.github.io).
The CPU temperature decoding follows [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) and the Linux k10temp driver.
The live picture format for web pages and its safety rules come from the protocol notes of the kraken-unleashed project.
The DeepCool LT360 Vision protocol comes from the notes of [deepcool-lt360-driver](https://github.com/hereisren/deepcool-lt360-driver) (MIT). WebView2 is started the way [OpenWebView2Loader](https://github.com/jchv/OpenWebView2Loader) does, and the readings passed to pages follow [NZXT's web integration types](https://github.com/NZXTCorp/web-integrations-types).

## License

Halcyon Control is free software under the [GNU General Public License](LICENSE), version 3 or later (`GPL-3.0-or-later`),
from version 3.3.0 on. You may use, change and share it, and whoever shares it, changed or not, has to pass on the source under the same license.
It comes with no warranty. Versions up to 3.2.0 were released under the MIT license and stay available under it.

The PawnIO files in `pawnio\` are separate programs under their own licenses:
the driver setup is GPL-2.0 or later and the three modules are LGPL-2.1. See [pawnio/THIRD-PARTY.txt](pawnio/THIRD-PARTY.txt).
The Yuji Syuku font in `assets\fonts\`, offered in the LCD Designer, is by the Yuji Project Authors under the
[SIL Open Font License 1.1](assets/fonts/OFL.txt).

Not affiliated with or endorsed by NZXT, Corsair, Lian Li, DeepCool or any other maker. Their names belong to them. Use at your own risk.