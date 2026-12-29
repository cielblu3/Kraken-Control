# LightDrivers.exe

OpenRGB's own drivers for lights on USB, as a program that the app starts for each device whose lights it runs with one of them. The app and this program talk over standard input and output; `host.cpp` says how.

- **Source:** [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB) at commit `a4d6ce27d8c031390cefa133e18d0257e3b898f2` (GPL-2.0-or-later), by Adam Honse and the OpenRGB contributors, with [hidapi](https://github.com/libusb/hidapi) 0.14.0 and [libusb](https://github.com/libusb/libusb) 1.0.27 (LGPL-2.1-or-later). `openrgb.patch` holds the changes to it.
- **Build:** `./build.sh` on Linux. It downloads those sources, builds the program and renews `src/rgb/openrgb.txt`, the list of devices by which the app knows when to start it.
- **Left out:** the drivers for graphics cards, memory, network lights and other systems; those OpenRGB itself turns off by default; ASUS motherboards, whose RGB headers the app runs itself; and the four that are under version 2 of the GPL only, which this project's version 3 does not allow (HIDLampArray, Mountain Everest 60, Lian Li Uni Hub SL and Gigabyte RGB Fusion 2 USB).
