#!/bin/sh
# Lists the files of OpenRGB that go into the helper: everything for lights on USB.
# Run in OpenRGB's folder.
#
# Left out are the drivers for the memory bus, graphics cards, network lights and other systems, and the
# files that are under version 2 of the GPL only, which this project's version 3 does not allow:
# HIDLampArray (and AsusROGOmniReceiver, which needs it), Mountain60, LianLiUniHubSL and GigabyteRGBFusion2USB.
{
    for d in Controllers/*/; do
        grep -rqE 'REGISTER_(HID|USB_SERIAL|WOOTING|DYNAMIC_HID)' "$d" --include=*.cpp && echo "$d"
    done
    for d in AMBX Arctic Corsair CorsairHydro2 CorsairHydro DygmaRaise ThrustmasterSol; do echo "Controllers/${d}Controller/"; done
} | sort -u | while read -r d; do find "$d" -name '*.cpp'; done |
    grep -vE '/[^/]*(_Linux|_FreeBSD|_FreeBSD_Linux|[^s]_MacOS)(\.cpp|/)' |
    grep -vE 'HIDLampArray|AsusROGOmniReceiver|Mountain60|LianLiUniHubSLController|GigabyteRGBFusion2USB|SMBus'
echo RGBController/RGBController.cpp
echo RGBController/RGBControllerKeyNames.cpp
echo StringUtils.cpp
echo JsonUtils.cpp
echo MathUtils.cpp
echo KeyboardLayoutManager/KeyboardLayoutManager.cpp
echo serial_port/serial_port.cpp
echo serial_port/find_usb_serial_port_win.cpp
echo dmiinfo/dmiinfo.cpp
echo wmi/wmi.cpp
echo qt/hsv.cpp
echo interop/DeviceGuard.cpp
echo interop/DeviceGuardLock.cpp
echo interop/DeviceGuardManager.cpp
