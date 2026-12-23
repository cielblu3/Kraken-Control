#!/bin/bash
# Builds LightDrivers.exe, the program with OpenRGB's drivers for lights on USB, on Linux with MinGW-w64
# (on Ubuntu: apt install g++-mingw-w64-x86-64-posix make patch git curl), and wine to renew the list of devices.
#   ./build.sh [folder to work in]
# It takes a few minutes. The sources are fixed versions: OpenRGB by its commit, the two libraries by their checksums.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${1:-/tmp/light-drivers}
commit=a4d6ce27d8c031390cefa133e18d0257e3b898f2
mkdir -p "$work" && cd "$work"

if [ ! -f src/.ready ]; then
    rm -rf src && git init -q src
    git -C src fetch -q --depth 1 https://gitlab.com/CalcProgrammer1/OpenRGB.git $commit
    git -C src checkout -q FETCH_HEAD
    patch -s -p1 -d src < "$here/openrgb.patch"
    touch src/.ready
fi
library() { # name, address, checksum
    [ -d "$1" ] && return
    curl -sSLf -o "$1.tgz" "$2"
    echo "$3  $1.tgz" | sha256sum -c --quiet
    mkdir "$1" && tar xzf "$1.tgz" -C "$1" --strip-components=1
}
library hidapi https://codeload.github.com/libusb/hidapi/tar.gz/refs/tags/hidapi-0.14.0 a5714234abe6e1f53647dd8cba7d69f65f71c558b7896ed218864ffcf405bcbd
library libusb https://codeload.github.com/libusb/libusb/tar.gz/refs/tags/v1.0.27 e8f18a7a36ecbb11fb820bd71540350d8f61bcd9db0d2e8c18a6fb80b214a3de

# Windows does not mind capitals in file names, Linux does.
mkdir -p include obj
for h in Windows Setupapi Wbemidl; do echo "#include <$(echo $h | tr A-Z a-z).h>" > include/$h.h; done
cat > include/config.h <<'END'
#define DEFAULT_VISIBILITY
#define ENABLE_LOGGING 1
#define PLATFORM_WINDOWS 1
#define PRINTF_FORMAT(a, b) __attribute__ ((__format__ (__printf__, a, b)))
#define HAVE_STRUCT_TIMESPEC 1
#define _WIN32_WINNT 0x0A00
END

{
    for d in . qt dependencies/{ColorWheel,CRCpp,json,httplib,hueplusplus-1.2.0/include,hueplusplus-1.2.0/include/hueplusplus,mdns,stb} dmiinfo hidapi_wrapper \
        i2c_smbus i2c_smbus/Windows interop net_port pci_ids scsiapi serial_port super_io KeyboardLayoutManager RGBController SPDAccessor SuspendResume wmi; do echo "-I$work/src/$d"; done
    (cd src && find Controllers -name '*.h' -printf '%h\n' | sort -u) | sed "s|^|-I$work/src/|"
    printf '%s\n' "-I$work/include" "-I$work/hidapi/hidapi" "-I$work/libusb/libusb" "-I$work/libusb/libusb/os"
} > flags.rsp
small="-Os -w -ffunction-sections -fdata-sections"
cxx="x86_64-w64-mingw32-g++-posix -std=c++17 $small -D_MBCS -DWIN32 -DWIN32_LEAN_AND_MEAN -DHID_HOTPLUG_ENABLED=0 -D_CRT_SECURE_NO_WARNINGS -D_WINSOCK_DEPRECATED_NO_WARNINGS @$work/flags.rsp"
cc="x86_64-w64-mingw32-gcc-posix $small @$work/flags.rsp"
(cd src && sh "$here/files.sh") > files
{
    objects=
    rule() { objects="$objects obj/$2.o"; printf 'obj/%s.o: %s\n\t@mkdir -p $(dir $@)\n\t@%s -c $< -o $@\n' "$2" "$1" "$3"; }
    while read -r f; do rule "src/$f" "${f%.cpp}" "$cxx"; done < files
    rule "$here/host.cpp" host "$cxx"
    rule hidapi/windows/hid.c hid "$cc"
    for f in core descriptor hotplug io strerror sync os/events_windows os/threads_windows os/windows_common os/windows_usbdk os/windows_winusb; do rule libusb/libusb/$f.c libusb/$f "$cc"; done
    printf 'all:%s\n' "$objects"
    echo "$objects" | tr ' ' '\n' > objects.rsp
} > Makefile
make -s -j"$(nproc)" all
x86_64-w64-mingw32-g++-posix -s -static -Wl,--gc-sections -Wl,--no-insert-timestamp -o "$here/LightDrivers.exe" @objects.rsp \
    -lsetupapi -lhid -lcfgmgr32 -lole32 -loleaut32 -lwbemuuid -lws2_32 -liphlpapi -lwinmm -ladvapi32 -luuid

if command -v wine > /dev/null; then
    {
        printf '# Every device the drivers in openrgb/ know, made with: LightDrivers.exe table\n# kind, vendor, product, interface, usage page, usage, bus, name; * is any\n'
        WINEDEBUG=-all wine "$here/LightDrivers.exe" table | tr -d '\r'
    } > "$here/../src/rgb/openrgb.txt"
fi
ls -l "$here/LightDrivers.exe"
