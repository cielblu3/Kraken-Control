# Changelog

## 2.6.0

- **Lian Li UNI FAN hubs** (UNI HUB SL, AL, SL-INF and V2): pick **Lian Li** next to **Fans**, and the fan curve and the fans' lighting drive the hub instead of the Kraken's fan header. The pump stays on the Kraken. Confirmed on a real UNI HUB SL-INF.
- **DeepCool LT360 Vision** screen support, until now only in pre-releases, is part of the stable release.
- Everything from 2.6.0-alpha.2 below.

## 2.6.0-alpha.2 (pre-release)

- **LCD Designer**, built into the program and working without internet. Pick **LCD Designer** in the **Show** menu and press **Open Designer**.
  - Drag and drop readings (CPU and GPU temperature, load, clock and power, GPU fan, liquid temperature, pump and fan speed, RAM), ring, arc and bar gauges, text, clocks with a date format, and pictures, GIFs or videos, over a background colour, image, GIF or video.
  - Resize with the corner handle or the mouse wheel, turn with the dot above, nudge with the arrow keys; every setting is in the panel on the right.
  - Layouts keep positions as fractions of the screen, so they fit any size and shape. The canvas follows the connected cooler: round 640 x 640 for the NZXT Kraken Elite, 854 x 480 for the DeepCool LT360 Vision (and its rotation). **Preview As** shows other screens.
  - Four starter layouts: CPU and GPU, Single Big Ring, Clock and Readings, Minimal. Each one lays itself out for round, wide and tall screens.
  - Import and export layouts as `.json` files.
  - Pictures you add are copied next to the layout in `%APPDATA%\KrakenControl\Designer`, which WebView2 opens under a made-up `.example` address, so nothing is fetched from the internet.
- **Readings for your own pages, offline:** any page shown with Web Integration gets `window.krakenControl.data` and a `krakencontrol-data` event once a second, with plain units, alongside NZXT CAM's `window.nzxt.v1` form. Pump and fan speeds are included there too.
- The web address you typed is kept while the designer's layout is shown, so switching back to **Web Integration** shows it again.
