# Changelog

## 4.0.0

- **Kraken Control is now Halcyon Control**, with a new icon, as it no longer belongs to one maker's cooler. The setup replaces Kraken Control and its service. Your settings, profiles and layouts are copied when the new app first starts, and the old ones stay where they were. Pin the app to the taskbar again if you had it there.
- **More coolers, not tested on real ones yet:** Corsair Commander Core and ST, and the pump and fans of the NZXT Kraken X42 to X73, Z53 to Z73, 2023, Elite 2023 and Plus 2024. Each is left alone until you check **Run This Cooler** on the **Devices** page.
- **The Corsair Commander Core XT** can run the fans, as a Lian Li hub does. Not tested yet either.
- **Windows Dynamic Lighting devices:** lights of any maker that follow the HID LampArray standard. Not tested yet.
- Your own web pages get the readings as `window.halcyonControl.data` and `halcyoncontrol-data`. The old names still work.
- **The app no longer goes by the maker of a device:** every driver now says what its device can do, and the worker, the settings and the pages follow that.
- **The sidebar only shows pages your devices have something for:** no Screen page without a screen, no Cooling page without a pump or fans.
- **Devices has a page of its own.** A new device is marked, and left alone until you turn it on there or choose **Leave Off**. Each one says whether its driver is Confirmed, Reported Working or Not Tested Yet.
- **Names come from OpenRGB's list or the device:** the app no longer has names of its own for devices. One that is not in OpenRGB's list is shown as it, or Windows, calls it. One that gives no name is shown by its kind or its USB ids.
- The **Devices** page is more compact. What to know about a device that runs is behind its info button.
- **Cooling:** the pump and the fans each have a card with their speed. Pick one, and the graph and the presets are for that one. The tray's presets still set both.
- **Lighting:** the devices are in a list by where they are: Cooling, Inside the PC and On the Desk.
- **Home** shows your lights in place of the screen on a PC without one, and how much memory is in use when there is room for it.
- A fan hub that runs without a cooler now shows its fans' speed.
- Fans on a hub now keep following the CPU or the graphics card while the cooler is not connected.
- The **Screen** page no longer lists keyboards, graphics cards and other devices without a screen above the preview.
- The diagnostic report lists every connected mouse, keyboard and other HID device by its ids, so a device the app does not know yet can be told apart. Serial numbers are left out.
- **OpenRGB's drivers for lights on USB**, for the devices this app has no driver of its own for: about 1,200 keyboards, mice, headsets, mouse mats, hubs, strips and motherboards by Logitech, SteelSeries, HyperX, Cooler Master, Thermaltake, Corsair, MSI, Roccat, Wooting and many others. A connected one appears on **Devices**, marked OpenRGB Driver and Not Tested Yet, and is left alone until you turn it on. The drivers run in a program of their own, which only starts for a device that is turned on and closes with the app.
- **ASUS motherboards** with an Aura USB controller are on **Devices** too, off until you turn them on. The app runs their addressable RGB headers, not the lights on the board itself. On a ROG Crosshair X870E Dark Hero, an earlier version of this driver made the Polymo panel go dark until the PC was shut down and started again, so read the note on the card first.
- **The window and the LCD Designer have Windows 11's Mica backdrop**, the blurred wallpaper. On Windows 10, or with Windows' transparency effects off, they have a plain dark background.
- Settings and profiles from 3.5 carry over, and 3.5 can still read the ones this version writes.

## 3.5.0

- **New Audio page, for the Razer Barracuda X** with its 2.4 GHz USB receiver: the headset becomes Windows' default sound device when it turns on, and the device from before comes back when it turns off. A device you pick by hand meanwhile is left alone. The microphone can follow too.
- It is off until you check **Switch When the Headset Turns On**, and until then the app does not open the receiver. It works while Kraken Control runs, also in the tray. The service does not switch sound, because the default sound device belongs to whoever is signed in.
- It takes the place of the separate Barracuda Switch program. The page says so if that is still running, as only one of them should do the job.
- **Tidier device lists:** the sidebar shows how many devices are connected, and names them when you rest the mouse on the number. In **Settings**, the devices are listed under Cooling, Lighting, Peripherals and Memory. Click a heading to fold its devices away; the app remembers it.
- **Corsair memory can go dark while the PC sleeps:** check **Turn Off While the PC Sleeps** under the memory in **Settings**, under Devices. The lights come back when the PC wakes up.

## 3.4.0

- **Lights of other makers, with drivers from OpenRGB:** 178 Razer keyboards, mice, laptops and accessories; Corsair Lighting Node Core and Pro, Commander Pro, LS100, LT100, Obsidian 1000D and SPEC-OMEGA RGB; NZXT Hue 2, Smart Device V2, RGB & Fan Controller, RGB Controller and the lights of the Kraken X3.
- **Corsair memory with lights** (Vengeance RGB, Dominator RGB) on PCs with an AMD processor, through the Kraken Control Service. The service writes only to the sticks' light controllers, never to the chips with the memory's settings. Read the notes in the README first.
- **They are new, and apart from Vengeance RGB DDR5 memory not tested on real devices yet.** Each is off until you check **Run This Device's Lights** in **Settings**, under Devices, and until then the app does not even open it. Please report how yours does, with the diagnostic report.
- They have all the effects the Kraken's lights have, Temperature Color and Custom Paint, are part of profiles, and follow **Same Lighting Everywhere**.

## 3.3.0

- **Keychron keyboards with QMK:** solid, breathing, fade, Temperature Color and 14 effects the keyboard runs itself, such as Pinwheel, Raindrops, Typing Heatmap and Splash. On a V1 Max (ANSI, with knob) every key can have its own color, if its firmware can. Check **Run the Keyboard's Lights**. It works by cable and, with firmware that takes commands through it, over the 2.4 GHz receiver, but not over Bluetooth. Nothing is stored in the keyboard.
- **Sapphire NITRO+ RX 9070 XT:** solid, breathing, fade, rainbow, spectrum cycle and Temperature Color for the card's lights, through AMD's driver, and **External Source**, which lets the card follow its RGB input. Check **Run the Card's Lights** and close Sapphire TriXX first.
- Both are off until you check them, are part of profiles, follow **Same Lighting Everywhere**, and work without a cooler connected. The service runs them too while the app is closed.
- **New license:** from this version on, Kraken Control is under the GNU General Public License, version 3 or later, instead of the MIT license. That allows it to share code with OpenRGB. Earlier versions stay under MIT.
- **US English** throughout: color, center, gray.

## 3.2.0

- **Runs as a Windows service:** the pump and fan curves, lights and screen now run from the moment Windows starts, at the sign-in screen, and after you quit the app. The service that reads the CPU temperature starts the app without a window while the app is closed, with your saved settings, and closes it again the moment you open Kraken Control, so only one of them talks to the cooler. Web pages need the app open (a service cannot run a browser); until then the screen shows the liquid temperature. The idle screen-off waits for the app too, because a service cannot see the keyboard and mouse.
- **Run as a Service** in Settings turns this off or on. It needs the service, which the setup adds with **Add the Kraken Control Service** (the option that was called Read the CPU Temperature).
- The service's copy of the app runs without any of the service's privileges, never writes to your settings, and keeps its own log in `Program Files\Kraken Control\Sensor`.

## 3.1.3

- **Layouts with a video or GIF background use much less CPU**, in the LCD Designer and on the screen: video frames are unpacked once and scaled by the app instead of by Windows (about ten times faster), and the text, numbers and graphs over a moving background are drawn only when they change instead of on every frame. With a video layout, about a third to half of the CPU of 3.1.2.
- **The Designer draws less:** one paint for each new picture of the layout, the panels around it left alone, and no more than the 20 pictures a second that videos are read at.

## 3.1.2

- **Smoother moving effects on the pump ring and the Kraken's fans:** Spectrum Wave, Marquee, Rainbow, Breathing and the other moving effects were sent four times a second. Now each picture is sent as soon as the cooler confirms the one before, up to 30 a second, and the app slows down by itself if the cooler falls behind. The diagnostic log notes the rate once a minute.

## 3.1.1

- **The LCD Designer's preview keeps playing** while the window is moved and while the Export or right-click menu is open. The layout is now drawn on a thread of its own, so the window stays smooth.
- **X, Y, W and H** fill in right after an element is added or duplicated.
- **Menus show shortcuts at the right**, such as Copy … Ctrl+C.

## 3.1.0

- **No more WebView2 for the LCD Designer:** the Designer and its layouts on the screen are now drawn by the app itself. WebView2 is only used for web pages, and only while one is chosen.
- **Much lighter:** with a Designer layout on the screen the app uses about 30 to 40 MB of memory instead of 110 to 190 MB, and the Designer opens in about half a second. Memory stays flat with GIF and video backgrounds.
- **The PC sleeps normally** with a Designer layout on the screen, as nothing keeps the display awake any more.
- **The Designer** looks and works as in 3.0, with every element, panel, tab, the color picker, undo, import and export. Dragging elements and the window is smooth, and animations pause while the window is moved.
- **Animations turn about the element's middle**, where the old drawing sometimes mirrored or spun them around the wrong point.
- **WebM videos** can be used as backgrounds (they need the free VP9 Video Extensions from the Microsoft Store; H.264 MP4 always works).

## 3.0.0

- **A new window:** a sidebar with **Home**, **Screen**, **Cooling**, **Lighting** and **Settings**, the profiles one click away under it, and the devices connected at its foot. Everything from 2.7 is still there; the Devices page is now part of Settings.
- **Only connected devices are shown:** a device appears in the sidebar, in Settings and on the other pages when it is plugged in, and goes when it is unplugged. With no cooler connected, Cooling and Lighting say so in place of controls that would do nothing.
- **Home** shows the screen live, and the CPU, GPU, liquid, load, pump and fans, each with a small graph of the last minute.
- **Screen** is a gallery in place of the Show and Saved menus: temperatures, LCD Designer layouts, GIFs and images, videos and web pages, with small pictures of them. Click one to put it on the screen; the cross in its corner takes it out of the gallery.
- **Several LCD Designer layouts:** a layout saved or shown in the designer stays in the gallery under its name. One saved under the same name replaces the older one.
- **CPU and GPU**, a new screen with both temperatures and the liquid's, drawn without a browser (Kraken only).
- **Web pages** shown before are remembered, up to 12.
- **Cooling** has the pump's and the fans' curves in one graph, with a line at the temperature now. A preset at the top sets both; each of them can still have its own below the graph. The Quiet preset is now called Silent.
- **Curves can follow the GPU**, as well as the CPU or the liquid. Without a reading they go by the liquid.
- **Lighting, many more effects:** pick a zone (the pump ring, or the fans) and the page lists only the effects it can do, with a moving preview of its LEDs.
  - Kraken: **Spectrum Wave, Marquee, Alternating, Candle** and **Starry Night**, drawn by the app.
  - Lian Li hubs: the hub's own effects, such as **Meteor, Tide, Runway, Neon, Mixing, Color Cycle** and **Tunnel**, as far as the hub has them. Fans with two rings can have one effect on the inner ring and another on the outer.
  - **Temperature Color:** the lights go from blue to red with the CPU, GPU or liquid temperature. **Custom Paint:** a color of its own for each LED.
  - Five speeds, a direction, and up to six colors where an effect uses them.
- **LCD Designer 3.0:** a new look with Add, Layers, Layouts and Themes at the left and the settings of what is selected at the right, under Data, Look, Motion and When.
  - **Layouts** shows the ones you saved and the starters as small pictures. Opening another one asks first if the one open has changes.
  - Elements are dragged onto the screen, and have **eight handles**: corners keep the proportions, sides stretch one way. **Snapping** to edges, centers and equal gaps, with lines that show it.
  - **Zoom** with Ctrl+wheel, move the view with Space or the middle button. The wheel alone no longer changes sizes.
  - Layers can be **named and grouped**, and have a right-click menu. Settings that several selected elements share change together.
  - Moving and changing an element draws only that element again, so layouts with many stay smooth.
- **A click on the tray icon** opens a small panel with temperatures, speeds, the profile, the cooling preset and a switch for the screen. A right-click still opens the menu, and a double-click the window.
- **LCD Screen On** turns the cooler's screen off by hand, until it is turned on again.
- **Temperature Unit:** °C or °F for the window, the panel and what the app draws on the screen. The cooler's own liquid temperature screen stays in °C, and layouts keep the unit set in them.

## 2.7.4

- **The PC can sleep again with a web page or LCD Designer layout on the screen:** a playing video and the pictures taken of the page for the cooler made WebView2 keep the display on, so Windows never turned it off or went to sleep. Now, 10 seconds before Windows would turn the display off or sleep (as the power plan says), the page is closed and the cooler keeps its last picture. Moving the mouse or pressing a key opens it again, which takes a second or so. As Windows starts counting again once the page lets go, the app turns the display off and puts the PC to sleep at the times set, unless another program asks to keep them on.

## 2.7.3

- **Reading and Gauge are one element:** add a Reading and pick its Style: Number, Arc, Ring, Half Circle or Bar. Changing the style keeps its reading, label, colors and size.
- **Sizes match:** Size is now how tall the digits are for every reading, so a Number and a gauge of the same size show the same digits. Saved layouts are converted and look as before.
- **Backgrounds and text no longer turn black after resizing** the LCD Designer or Web Integration window. Web pages now draw in a GPU process of their own, which WebView2 starts again by itself if the graphics card resets, instead of inside its main process, where nothing could recover.
- **Much less GPU use for still layouts:** a designer layout where nothing moves by itself (no video, GIF, animation, slideshow or fast graph) is pictured for the cooler twice a second instead of at the chosen frame rate. Readings change once a second, so it looks the same.
- **Diagnostic log can be turned off:** Settings has "Keep a Diagnostic Log", on for a new install. Turned off, nothing is written and the old log is removed.
- **Drop-downs match the LCD Designer's:** the Show, Profile, Apps, saved pictures, night hours and tray menus are now drawn by the app, like the Designer's drop-downs: a dark rounded panel, the chosen item checked in the accent color. They work with the mouse and the arrow keys.
- **LCD Designer:** the picture button says "Change" (or "Choose"), which fits in the button.
- **Less GPU use in the LCD Designer:** a graph is drawn again only when its line has moved by half a pixel, so a graph of minutes redraws a few times a second instead of 30, and the designer stops drawing while it is minimized.
- **The LCD Designer no longer stays black** after part of WebView2 stops: the designer's page loads again by itself, and if WebView2 as a whole stopped, it is started again with the screen and the designer, without restarting the app.
- **Readings no longer flash "--"** when one is missing for a moment, such as a graphics card's speed: the last value stays for up to 5 seconds.
- **Graphs glide instead of jumping:** with Scroll Smoothly on, a graph's line runs a couple of seconds behind the readings and is drawn along its final curve, so its end always reaches the right edge with no hook, and nothing already drawn changes shape when a new reading comes in, even when readings come late. The number shows the newest reading. Old readings slide out smoothly at the left edge of the graph's box instead of sticking out past it and being cut off once a second, and its range widens and narrows gradually instead of jumping. Such a graph keeps the cooler's screen at the chosen frame rate; turn Scroll Smoothly off to save the graphics card.
- **Graphs:** can show as little as the last 5 seconds, draw curved lines with three levels of smoothing, and scroll smoothly between readings.
- **Gauge units** can have their own color and size.
- **Yuji Syuku font** comes with the app for the LCD Designer, and shows on the cooler's screen too.
- **The designer's preview no longer flashes** while you edit: pictures, videos and GIFs keep playing instead of loading again on every change, animations keep their place, and a slideshow stays on its slide.
- **Smooth animations:** buttons, options, checkboxes and sliders fade in and out on hover, the chosen option slides to a new choice, pages fade in, and the wheel scrolls smoothly. Frames follow the screen's refresh rate, scrolling moves what is already drawn instead of drawing the whole window again, and a new page fades in from a picture of itself, so it stays smooth. The window only draws these while something moves, so it uses no more CPU when nothing does. The LCD Designer's buttons and lists fade as well.
- **No more Max Speed slider on curves:** the highest point of a curve is the fastest the pump or fans run. A Max Speed you set before is folded into your curves once, so they keep running as they did (a preset with a cap becomes a Custom curve). Fixed keeps its own speed slider.
- **LCD Designer, many more options:**
  - Gauges: a **Number Only** style (just the value and label, no gauge), any **arc length** from 30° to 360°, **fill the other way**, **tick marks**, track opacity, glow, the label above or below the value, and their own sizes, weight and label color. Show Unit can be turned off.
  - Readings: the label **above, below, left or right**, its own size and weight, a **smaller unit**, text before and after the value, and left, center or right alignment.
  - Graphs: grid lines, fill opacity and text size. Clocks: alignment. Pictures: cut to a circle, a border and glow.
  - **For every element:** a **shadow** (color, blur and offset), **mirror**, **blend** with what is behind it, glow, and **animation** (pulse, breathe, blink, float, spin or sway, at any speed).
  - **Show only when:** any element can appear only while a reading is at or above, or below, a value, like a warning sign above 85 °C. The editor shows it faded while it would be hidden.
  - **Readings inside text:** write {cpu.temp}, {gpu.load}, {pump} or any reading in a Text element, with :1 or :2 for decimals.
  - Text: capitals, line height, outline, and a gradient at any angle. Gauges: a **needle**. Pictures: color strength and brightness.
  - The settings panel is tidier: every element's settings are in the same groups (Style, Look, Label, Warning, Panel, Effects, Visibility, Place), and each group folds away.
  - Layouts made before keep their look.
- **Clearer wording** across the window: Fixed instead of Fixed Speed, a Follows label for the CPU or Liquid choice, Stay On / Turn Off for the screen schedule, Don't Change for lights, and shorter notes.

## 2.7.2

- **Pages:** the window now has **Home**, **Devices** and **Settings** at the top. Home keeps the screen, profiles, pump, fans and lighting; Settings has the app's options and the screen schedule.
- **Devices page:** the NZXT Kraken Elite V2, a Lian Li UNI FAN hub and the DeepCool LT360 Vision each have a card that says whether it is connected and what it runs. Running the fans from a Lian Li hub is switched on there, in place of the NZXT / Lian Li switch on the Fans card.
- **The preview shows a web page or designer layout live**, up to 20 times a second while the window is open, instead of a picture now and then. It shows on the Home page only.
- **Fixed: the LCD Designer's elements could not be dragged with the mouse.** The screen is drawn anew on every move, which dropped the element being held after the first step; the drag now follows the mouse until the button is let go.
- **Fixed: Cancel and Use This were cut off** at the bottom of the Position and Size window.

## 2.7.0

- **Fixed: the LCD Designer's drop-down lists did not open** (Screen / Preview As, Start From a Layout, and the color boxes). They were the browser's own pop-ups, which open as separate windows; the designer's window pulled the keyboard focus back into the page every time it got focus, and that closed them at once. The designer now has its own drop-downs and color picker, drawn inside the page, and only takes focus when its window is switched to. Long lists, like fonts, can be searched by typing; arrow keys and Enter work too.
- **A much more flexible LCD Designer:**
  - **New elements:** **Graph** (a reading over the last 30 seconds to 10 minutes, filled or as a line, scaled to fit), **Shape** (rectangle, circle or oval, ring and line, with gradients, corners, borders and glow) and **Icon** (12 line icons drawn for the program: CPU, graphics card, liquid, fan, pump, thermometer, power and more).
  - **Text styles:** any font installed on the PC, weight from Light to Black, italic, letter spacing, gradient colors and glow. Any element can sit on a **background panel** with its own color, opacity, corners, padding and a blur of what is behind it.
  - **Readings:** °C or °F, 0 to 2 decimals, a **warning color** from a value you choose, and a hotter color toward the top of gauges. Gauges come as arcs, rings, half circles or bars, with round or square ends.
  - **Backgrounds:** a color, a straight or round **gradient**, a picture, GIF or **video loop**, or a **slideshow** of pictures, with blur and darkening.
  - **Layers** panel: the front element on top, drag to reorder, hide and lock. **Multi-select** with Shift or Ctrl, **align** to the screen or to each other and space evenly, **snap** to the middle and to other elements with guide lines, and an optional **grid**.
  - **Undo and redo** (Ctrl+Z, Ctrl+Y), **copy, cut, paste and duplicate** (Ctrl+C, X, V, D), Ctrl+A, and [ and ] to move an element back or forward.
  - **Themes:** Ice, Ember, Neon, Ocean, Forest, Sunset and Mono recolor the whole layout at once.
  - **Ten starter layouts:** CPU and GPU, Single Big Ring, Clock and Readings, Minimal, Four Gauges, Temperature Graph, Neon Glow, Icons and Readings, Liquid and Pump, and Empty. Each lays itself out for round, wide and tall screens.
  - **Export with pictures:** **Export ▸ Layout With Its Pictures** makes one `.zip` with the layout and every picture it uses; **Import** opens it again on any PC, keeping your other pictures apart.
  - **Profiles remember the layout:** a profile saved while the screen shows the designer's layout keeps that layout and puts it back when you switch to it, also when an app switches profiles.
  - Closing the designer with unsaved changes asks whether to save them.
- Layouts from 2.6 open as they were.

## 2.6.0

- **Lian Li UNI FAN hubs** (UNI HUB SL, AL, SL-INF and V2): pick **Lian Li** next to **Fans**, and the fan curve and the fans' lighting drive the hub instead of the Kraken's fan header. The pump stays on the Kraken. Confirmed on a real UNI HUB SL-INF.
- **DeepCool LT360 Vision** screen support, until now only in pre-releases, is part of the stable release.
- Everything from 2.6.0-alpha.2 below.

## 2.6.0-alpha.2 (pre-release)

- **LCD Designer**, built into the program and working without internet. Pick **LCD Designer** in the **Show** menu and press **Open Designer**.
  - Drag and drop readings (CPU and GPU temperature, load, clock and power, GPU fan, liquid temperature, pump and fan speed, RAM), ring, arc and bar gauges, text, clocks with a date format, and pictures, GIFs or videos, over a background color, image, GIF or video.
  - Resize with the corner handle or the mouse wheel, turn with the dot above, nudge with the arrow keys; every setting is in the panel on the right.
  - Layouts keep positions as fractions of the screen, so they fit any size and shape. The canvas follows the connected cooler: round 640 x 640 for the NZXT Kraken Elite, 854 x 480 for the DeepCool LT360 Vision (and its rotation). **Preview As** shows other screens.
  - Four starter layouts: CPU and GPU, Single Big Ring, Clock and Readings, Minimal. Each one lays itself out for round, wide and tall screens.
  - Import and export layouts as `.json` files.
  - Pictures you add are copied next to the layout in `%APPDATA%\KrakenControl\Designer`, which WebView2 opens under a made-up `.example` address, so nothing is fetched from the internet.
- **Readings for your own pages, offline:** any page shown with Web Integration gets `window.krakenControl.data` and a `krakencontrol-data` event once a second, with plain units, alongside NZXT CAM's `window.nzxt.v1` form. Pump and fan speeds are included there too.
- The web address you typed is kept while the designer's layout is shown, so switching back to **Web Integration** shows it again.
