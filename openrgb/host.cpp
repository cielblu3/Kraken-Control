/*---------------------------------------------------------*\
| The helper that runs OpenRGB's drivers for this app.      |
|                                                           |
| It looks after the lights of one kind of device, and is   |
| only started once somebody has them run by the app:       |
|                                                           |
|   LightDrivers open <vendor> <product> [LEDs,LEDs,...]    |
|                                                           |
| It answers with lines on standard output, tab between the |
| fields:                                                   |
|   device <name> <1 when each change is stored in it>      |
|   strip  <name> <LEDs> <most LEDs, if they can be set>    |
|   log    <text>                                           |
|   ready  or  error <text>                                 |
| Then it takes lines on standard input: "c" and six hex    |
| digits for each LED, or "p", answered with "ok". It ends  |
| when the input does.                                      |
|                                                           |
|   LightDrivers table                                      |
|                                                           |
| lists every device it knows, for src/rgb/openrgb.txt.     |
|                                                           |
| This file stands in for OpenRGB's DetectionManager,       |
| ResourceManager, SettingsManager and LogManager. Parts of |
| the matching are taken from DetectionManager.cpp by Adam  |
| Honse.                                                    |
|                                                           |
| SPDX-License-Identifier: GPL-3.0-or-later                 |
\*---------------------------------------------------------*/

#include <atomic>
#include <cstdarg>
#include <cstdio>
#include <iostream>
#include <mutex>
#include <set>
#include <string>
#include <thread>
#include <vector>
#include <windows.h>
#include <oleauto.h>
#include "DetectionManager.h"
#include "LogManager.h"
#include "ResourceManager.h"
#include "SettingsManager.h"

/*---------------------------------------------------------*\
| What the drivers register before main starts              |
\*---------------------------------------------------------*/
struct Usb     { std::string name; DeviceDetectorFunction function; };
template<class T> static std::vector<T>& list() { static std::vector<T> v; return v; }

static std::mutex                   found_mutex;
static std::vector<RGBController*>  found;
static std::atomic<bool>            detecting{true};

/*---------------------------------------------------------*\
| Drivers that find their devices themselves, without       |
| telling which ones these are                              |
\*---------------------------------------------------------*/
static const struct { const char* name; int vid; int pid; const char* shown; } SELF_FOUND[] =
{
    { "Arctic RGB controller",      0x1A86, 0x7523, "Arctic RGB Controller"         },
    { "Corsair H100i v2",           0x1B1C, 0x0C09, "Corsair H100i v2"              },
    { "Corsair Hydro Series",       0x1B1C, 0x0C12, "Corsair H150i PRO RGB"         },
    { "Corsair Hydro Series",       0x1B1C, 0x0C13, "Corsair H115i PRO RGB"         },
    { "Corsair Hydro Series",       0x1B1C, 0x0C15, "Corsair H100i PRO RGB"         },
    { "Dygma Raise",                0x1209, 0x2201, "Dygma Raise"                   },
    { "Lian Li Uni Hub",            0x0CF2, 0x7750, "Lian Li Uni Hub"               },
    { "Lian Li Universal Screen",   0x0416, 0x8050, "Lian Li Universal Screen"      },
    { "Philips amBX",               0x0471, 0x083F, "Philips amBX"                  },
    { "Thrustmaster Sol",           0x044F, 0x0420, "Thrustmaster Sol F16 Right"    },
    { "Thrustmaster Sol",           0x044F, 0x0421, "Thrustmaster Sol F18 Right"    },
    { "Thrustmaster Sol",           0x044F, 0x0422, "Thrustmaster Sol-R Right"      },
    { "Thrustmaster Sol",           0x044F, 0x0428, "Thrustmaster Sol F16 Left"     },
    { "Thrustmaster Sol",           0x044F, 0x0429, "Thrustmaster Sol F18 Left"     },
    { "Thrustmaster Sol",           0x044F, 0x042A, "Thrustmaster Sol-R Left"       },
};

/*---------------------------------------------------------*\
| Not with these drivers: ASUS motherboards, as the app     |
| runs only their headers, and the cooler it runs itself    |
\*---------------------------------------------------------*/
static bool barred(const std::string& name, int vid, int pid)
{
    if(vid == 0x0B05 && (name.find("Motherboard") != std::string::npos || name.find("Addressable") != std::string::npos)) return true;
    return vid == 0x1E71 && pid == 0x3012;
}

/*---------------------------------------------------------*\
| Output                                                    |
\*---------------------------------------------------------*/
static std::mutex out_mutex;

static std::string clean(std::string s)
{
    for(char& c : s) if((unsigned char)c < 32) c = ' ';
    while(!s.empty() && s.back() == ' ') s.pop_back();
    return s;
}

static void say(const std::string& line)
{
    std::lock_guard<std::mutex> lock(out_mutex);
    fwrite(line.data(), 1, line.size(), stdout);
    fputc('\n', stdout);
    fflush(stdout);
}

/*---------------------------------------------------------*\
| DetectionManager                                          |
\*---------------------------------------------------------*/
DetectionManager* DetectionManager::instance = nullptr;
DetectionManager::DetectionManager()  {}
DetectionManager::~DetectionManager() {}
DetectionManager* DetectionManager::get() { if(!instance) instance = new DetectionManager(); return instance; }

bool BasicHIDBlock::matching_id(hid_device_info* info)
{
    return vid == info->vendor_id && (pid == info->product_id || pid == HID_PID_ANY);
}

bool BasicHIDBlock::compare(hid_device_info* info)
{
    return matching_id(info)
        && (usage_page == HID_USAGE_PAGE_ANY || usage_page == info->usage_page)
        && (usage      == HID_USAGE_ANY      || usage      == info->usage)
        && (interface  == HID_INTERFACE_ANY  || interface  == info->interface_number)
        && (bus        == HID_BUS_ANY        || bus        == (int)info->bus_type);
}

template<class B, class F> static void keep_hid(std::string name, F detector, int vid, int pid, int interface, int usage_page, int usage, bool enabled, int bus)
{
    /*-----------------------------------------------------*\
    | OpenRGB turns some off by default because they are    |
    | known to do harm. Those for any vendor guess.         |
    \*-----------------------------------------------------*/
    if(!enabled || vid == HID_VID_ANY || barred(name, vid, pid)) return;

    B b;
    b.name = name; b.function = detector; b.vid = vid; b.pid = pid; b.interface = interface;
    b.usage_page = usage_page; b.usage = usage; b.bus = bus; b.enabled_by_default = enabled;
    list<B>().push_back(b);
}

void DetectionManager::RegisterHIDDeviceDetector(std::string name, HIDDeviceDetectorFunction detector, int vid, int pid, int interface, int usage_page, int usage, bool enabled, int bus)
{
    keep_hid<HIDDeviceDetectorBlock>(name, detector, vid, pid, interface, usage_page, usage, enabled, bus);
}
void DetectionManager::RegisterHIDWrappedDeviceDetector(std::string name, HIDWrappedDeviceDetectorFunction detector, int vid, int pid, int interface, int usage_page, int usage, bool enabled, int bus)
{
    keep_hid<HIDWrappedDeviceDetectorBlock>(name, detector, vid, pid, interface, usage_page, usage, enabled, bus);
}
void DetectionManager::RegisterUSBSerialDeviceDetector(std::string name, USBSerialDeviceDetectorFunction detector, int vid, int pid, bool enabled)
{
    if(enabled) list<USBSerialDeviceDetectorBlock>().push_back({ name, detector, (uint16_t)vid, (uint16_t)pid, enabled });
}
void DetectionManager::RegisterDeviceDetector(std::string name, DeviceDetectorFunction detector, bool enabled)
{
    if(enabled) list<Usb>().push_back({ name, detector });
}
void DetectionManager::RegisterPreDetectionHook(PreDetectionHookFunction hook)          { list<PreDetectionHookFunction>().push_back(hook); }
void DetectionManager::RegisterDynamicDetector(std::string, DynamicDetectorFunction)    {}
void DetectionManager::WaitForDetection()                                               { while(detecting) std::this_thread::sleep_for(std::chrono::milliseconds(20)); }
void DetectionManager::RegisterRGBController(RGBController* c, const std::string&)      { std::lock_guard<std::mutex> lock(found_mutex); found.push_back(c); }

/*---------------------------------------------------------*\
| ResourceManager and SettingsManager: no settings, so the  |
| drivers use their defaults                                |
\*---------------------------------------------------------*/
ResourceManager::ResourceManager()  {}
ResourceManager::~ResourceManager() {}
ResourceManager* ResourceManager::get()                     { static ResourceManager* r = new ResourceManager(); return r; }
SettingsManager* ResourceManager::GetSettingsManager()      { static SettingsManager* s = new SettingsManager(); return s; }

SettingsManager::SettingsManager()  {}
SettingsManager::~SettingsManager() {}
nlohmann::json SettingsManager::GetSettings(std::string section)
{
    /*-----------------------------------------------------*\
    | Logitech mice behind a receiver go to the newer of    |
    | OpenRGB's two drivers, which copes with one that is   |
    | asleep                                                |
    \*-----------------------------------------------------*/
    if(section != "Detectors") return nlohmann::json::object();
    nlohmann::json off;
    for(const char* mouse : { "G900", "G403", "G903", "G703", "G Pro", "G502", "G703 HERO", "G903 HERO" }) off["Logitech " + std::string(mouse) + " Wireless Gaming Mouse"] = false;
    off["Logitech Powerplay Mat"] = false;
    return { { "detectors", off } };
}
nlohmann::json SettingsManager::GetSettingsSchema(std::string)                          { return nlohmann::json::object(); }
void SettingsManager::ModifySettings(std::string, nlohmann::json, bool)                 {}
void SettingsManager::ModifySettingsFromJsonString(std::string, bool)                   {}
void SettingsManager::SetSettings(std::string, nlohmann::json, bool)                    {}
void SettingsManager::SetSettingsFromJsonString(std::string, bool)                      {}
void SettingsManager::LoadSettings(const filesystem::path&)                             {}
void SettingsManager::SaveSettings()                                                    {}

/*---------------------------------------------------------*\
| LogManager: errors and warnings go to the app, a few      |
\*---------------------------------------------------------*/
LogManager::LogManager()  {}
LogManager::~LogManager() {}
LogManager* LogManager::get()               { static LogManager* l = new LogManager(); return l; }
unsigned int LogManager::GetLogLevel()      { return LL_WARNING; }

static std::mutex   unlit_mutex;
static std::string  unlit;      // a device that answered and has no lights
static std::string  paired;     // one a receiver knows, that did not have to answer

void LogManager::LogEntry(const char*, int, unsigned int level, const char* fmt, ...)
{
    static std::atomic<int> left{20};
    char text[400];
    va_list va;
    va_start(va, fmt);
    vsnprintf(text, sizeof(text), fmt, va);
    va_end(va);

    if(std::string(fmt).find("no RGB features found") != std::string::npos)
    {
        va_start(va, fmt);
        va_arg(va, const char*);
        std::lock_guard<std::mutex> lock(unlit_mutex);
        unlit = clean(va_arg(va, const char*));
        va_end(va);
    }
    if(std::string(fmt).find("' is device %s") != std::string::npos)
    {
        va_start(va, fmt);
        va_arg(va, int);
        int slot = va_arg(va, int), pid = va_arg(va, int);
        std::string name = clean(va_arg(va, const char*));
        va_end(va);
        snprintf(text, sizeof(text), "Paired in slot %d: %04x %s", slot, pid, name.c_str());
        { std::lock_guard<std::mutex> lock(unlit_mutex); paired = name.empty() ? "wireless device" : name; }
        level = LL_WARNING;     // without the serial number
    }
    if(level > LL_WARNING || left-- <= 0) return;
    say("log\t" + clean(text));
}

/*---------------------------------------------------------*\
| Part of Microsoft's compiler, not of the one used here    |
\*---------------------------------------------------------*/
namespace _com_util
{
    BSTR WINAPI ConvertStringToBSTR(const char* text)
    {
        if(!text) return nullptr;
        int n = MultiByteToWideChar(CP_ACP, 0, text, -1, nullptr, 0);
        BSTR b = SysAllocStringLen(nullptr, n > 0 ? n - 1 : 0);
        if(b && n > 0) MultiByteToWideChar(CP_ACP, 0, text, -1, b, n);
        return b;
    }
}

/*---------------------------------------------------------*\
| Finding                                                   |
\*---------------------------------------------------------*/
static const hidapi_wrapper WRAPPER =
{
    nullptr,
    (hidapi_wrapper_send_feature_report)        hid_send_feature_report,
    (hidapi_wrapper_get_feature_report)         hid_get_feature_report,
    (hidapi_wrapper_write)                      hid_write,
    (hidapi_wrapper_get_input_report)           hid_get_input_report,
    (hidapi_wrapper_get_serial_number_string)   hid_get_serial_number_string,
    (hidapi_wrapper_open_path)                  hid_open_path,
    (hidapi_wrapper_enumerate)                  hid_enumerate,
    (hidapi_wrapper_free_enumeration)           hid_free_enumeration,
    (hidapi_wrapper_close)                      hid_close,
    (hidapi_wrapper_error)                      hid_error,
};

static size_t keep(const DetectedControllers& v)
{
    std::lock_guard<std::mutex> lock(found_mutex);
    found.insert(found.end(), v.begin(), v.end());
    return v.size();
}

/*---------------------------------------------------------*\
| The older driver for Logitech's receivers would come      |
| first and get in the way of the newer one                 |
\*---------------------------------------------------------*/
static bool replaced(const std::string& name) { return name == "Logitech Lightspeed Receiver" || name == "Logitech G Powerplay Mousepad"; }

static void detect(int vid, int pid)
{
    for(auto& hook : list<PreDetectionHookFunction>()) hook();

    hid_device_info* all = hid_enumerate(vid, pid);
    for(hid_device_info* i = all; i; i = i->next)
    {
        for(auto& d : list<HIDDeviceDetectorBlock>())        if(!replaced(d.name) && d.compare(i) && keep(d.function(i, d.name))) break;
        for(auto& d : list<HIDWrappedDeviceDetectorBlock>()) if(d.compare(i) && keep(d.function(WRAPPER, i, d.name))) break;
    }
    hid_free_enumeration(all);

    bool serial = false;
    for(auto& d : list<USBSerialDeviceDetectorBlock>()) serial |= d.vid == vid && d.pid == pid;
    if(serial)
    {
        for(auto& port : find_usb_serial_ports()) if(port.vendor_id == vid && port.product_id == pid)
        {
            for(auto& d : list<USBSerialDeviceDetectorBlock>()) if(d.vid == vid && d.pid == pid && keep(d.function(&port, d.name))) break;
        }
    }

    std::string self;
    for(auto& s : SELF_FOUND) if(s.vid == vid && s.pid == pid) self = s.name;
    for(auto& d : list<Usb>()) if(d.name == self) keep(d.function());

    detecting = false;

    /*-----------------------------------------------------*\
    | Devices behind a wireless receiver may answer later   |
    \*-----------------------------------------------------*/
    if(vid == 0x046D) for(int i = 0; i < 60; i++)
    {
        { std::lock_guard<std::mutex> lock(found_mutex); if(!found.empty()) break; }
        { std::lock_guard<std::mutex> lock(unlit_mutex); if(!unlit.empty()) break; }
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
    }
}

/*---------------------------------------------------------*\
| Lighting                                                  |
\*---------------------------------------------------------*/
struct Lit
{
    RGBController*              c;
    int                         mode;
    bool                        whole;      // the mode has a few colors of its own, not one for each LED
    std::vector<unsigned int>   leds;       // which LED each color is for, in the order of the strips
};

/*---------------------------------------------------------*\
| The mode for colors from outside. One that is not stored  |
| in the device at each change comes first.                 |
\*---------------------------------------------------------*/
static int pick_mode(RGBController* c)
{
    auto has_colors = [&](unsigned int m) { unsigned int k = c->GetModeColorMode(m); return k == MODE_COLORS_PER_LED || k == MODE_COLORS_MODE_SPECIFIC; };
    for(unsigned int stored = 0; stored < 2; stored++)
    {
        auto fits = [&](unsigned int m) { return has_colors(m) && ((c->GetModeFlags(m) & MODE_FLAG_AUTOMATIC_SAVE) != 0) == (stored != 0); };
        for(const char* name : { "Direct", "Custom", "Static" })
            for(unsigned int m = 0; m < c->GetModeCount(); m++) if(c->GetModeName(m) == name && fits(m)) return m;
        for(unsigned int m = 0; m < c->GetModeCount(); m++) if(c->GetModeColorMode(m) == MODE_COLORS_PER_LED && !(c->GetModeFlags(m) & MODE_FLAG_HAS_SPEED) && fits(m)) return m;
    }
    return -1;
}

static void strip(const std::string& name, size_t n, unsigned int most)
{
    say("strip\t" + clean(name) + "\t" + std::to_string(n) + "\t" + std::to_string(most));
}

static void describe(Lit& l, const std::string& prefix, const std::vector<unsigned int>& sizes, size_t& next_size)
{
    RGBController* c = l.c;
    const unsigned int NONE = 0xFFFFFFFF;

    if(l.whole)
    {
        unsigned int n = c->GetModeColorsCount(l.mode);
        for(unsigned int i = 0; i < n; i++) l.leds.push_back(i);
        strip(prefix + (n == 1 ? "Color" : "Colors"), n, 0);
        return;
    }

    unsigned int singles = 0;
    for(unsigned int z = 0; z < c->GetZoneCount(); z++)
    {
        unsigned int lo = c->GetZoneLEDsMin(z), hi = c->GetZoneLEDsMax(z);
        if(lo != hi && next_size < sizes.size())
        {
            zone set       = c->GetZone(z);
            set.leds_count = std::min(std::max(sizes[next_size], lo), hi);
            set.flags     |= ZONE_FLAG_MANUALLY_CONFIGURED_SIZE;
            c->ConfigureZone(z, set);
        }
        if(lo != hi) next_size++;
        else if(c->GetLEDsInZone(z) == 1) singles++;
    }

    std::vector<unsigned int> lone;
    for(unsigned int z = 0; z < c->GetZoneCount(); z++)
    {
        unsigned int start = c->GetZoneStartIndex(z), n = c->GetLEDsInZone(z);
        bool sized = c->GetZoneLEDsMin(z) != c->GetZoneLEDsMax(z);
        std::set<unsigned int> rest;
        for(unsigned int i = 0; i < n; i++) rest.insert(i);

        /*-------------------------------------------------*\
        | Keys and the like: the rows of the surface        |
        \*-------------------------------------------------*/
        matrix_map_type map = c->GetZoneMatrixMap(z);
        if(!sized && map.height > 1 && map.map.size() >= (size_t)map.height * map.width)
        {
            for(unsigned int y = 0; y < map.height; y++)
            {
                size_t before = l.leds.size();
                for(unsigned int x = 0; x < map.width; x++)
                {
                    unsigned int i = map.map[y * map.width + x];
                    if(i != NONE && rest.erase(i)) l.leds.push_back(start + i);
                }
                if(l.leds.size() > before) strip("", l.leds.size() - before, 0);
            }
            if(rest.empty()) continue;
        }
        else if(!sized && n == 1 && singles > 8) { lone.push_back(start); continue; }

        for(unsigned int i : rest) l.leds.push_back(start + i);
        if(!rest.empty() || sized) strip(prefix + c->GetZoneName(z), rest.size(), sized ? c->GetZoneLEDsMax(z) : 0);
    }
    if(!lone.empty())
    {
        l.leds.insert(l.leds.end(), lone.begin(), lone.end());
        strip(prefix + "Lights", lone.size(), 0);
    }
}

static void show(std::vector<Lit>& lit, const std::string& line)
{
    size_t at = 1;
    auto digit = [&](size_t i) -> unsigned int { char k = line[i]; return k <= '9' ? k - '0' : (k | 32) - 'a' + 10; };
    for(Lit& l : lit)
    {
        for(unsigned int led : l.leds)
        {
            if(at + 6 > line.size()) return;
            unsigned int v = 0;
            for(int i = 0; i < 6; i++) v = v << 4 | (digit(at + i) & 15);
            at += 6;
            RGBColor color = ToRGBColor((v >> 16 & 255), (v >> 8 & 255), (v & 255));
            if(l.whole) l.c->SetModeColor(l.mode, led, color); else l.c->SetColor(led, color);
        }
        if(l.whole) l.c->UpdateMode(); else if(!l.leds.empty()) l.c->UpdateLEDs();
    }
}

/*---------------------------------------------------------*\
| Vendor and product 0: a small keyboard and a strip that   |
| are not there, for tests and the app's demo               |
\*---------------------------------------------------------*/
class Simulated : public RGBController
{
public:
    Simulated()
    {
        name = "Simulated Keyboard";
        type = DEVICE_TYPE_KEYBOARD;

        mode direct;
        direct.name       = "Direct";
        direct.flags      = MODE_FLAG_HAS_PER_LED_COLOR;
        direct.color_mode = MODE_COLORS_PER_LED;
        modes.push_back(direct);

        const unsigned int NONE = 0xFFFFFFFF;
        unsigned int map[3 * 6] = { 0, 1, 2, 3, 4, 5,   6, 7, 8, 9, 10, NONE,   11, NONE, 12, NONE, 13, 14 };
        zone keys;
        keys.name = "Keyboard"; keys.type = ZONE_TYPE_MATRIX;
        keys.leds_min = keys.leds_max = keys.leds_count = 15;
        keys.matrix_map.Set(3, 6, map);
        zones.push_back(keys);

        zone edge;
        edge.name = "Edge"; edge.type = ZONE_TYPE_LINEAR;
        edge.leds_min = 0; edge.leds_max = 60; edge.leds_count = 0;
        zones.push_back(edge);
        fill();
    }
    ~Simulated() { Shutdown(); }

    void DeviceConfigureZone(int) { fill(); }
    void DeviceUpdateMode() {}
    void DeviceUpdateLEDs()
    {
        static int told = 0;
        if(told++ >= 100) return;
        char text[16];
        std::string all = "log\tshown";
        for(RGBColor c : colors) { snprintf(text, sizeof(text), " %02x%02x%02x", RGBGetRValue(c), RGBGetGValue(c), RGBGetBValue(c)); all += text; }
        say(all);
    }

private:
    void fill()
    {
        leds.clear();
        for(zone& z : zones) for(unsigned int i = 0; i < z.leds_count; i++) { led one; one.name = z.name + " " + std::to_string(i + 1); leds.push_back(one); }
        SetupColors();
    }
};

static int table()
{
    auto row = [](const char* kind, const std::string& name, int vid, int pid, int interface, int page, int usage, int bus)
    {
        printf("%s\t%04x\t", kind, vid);
        if(pid < 0) printf("*"); else printf("%04x", pid);
        for(int v : { interface, page, usage, bus }) { if(v < 0) printf("\t*"); else printf("\t%x", v); }
        printf("\t%s\n", clean(name).c_str());
    };
    for(auto& d : list<HIDDeviceDetectorBlock>())        row("hid", d.name, d.vid, d.pid, d.interface, d.usage_page, d.usage, d.bus);
    for(auto& d : list<HIDWrappedDeviceDetectorBlock>()) row("hid", d.name, d.vid, d.pid, d.interface, d.usage_page, d.usage, d.bus);
    for(auto& d : list<USBSerialDeviceDetectorBlock>())  row("usb", d.name, d.vid, d.pid, -1, -1, -1, -1);
    for(auto& s : SELF_FOUND)
        for(auto& d : list<Usb>()) if(d.name == s.name)  row("usb", s.shown, s.vid, s.pid, -1, -1, -1, -1);
    return 0;
}

int main(int argc, char** argv)
{
    std::string what = argc > 1 ? argv[1] : "";
    if(what == "table") return table();
    if(what != "open" || argc < 4)
    {
        printf("This program is started by the app when a device needs one of OpenRGB's drivers.\n");
        return 1;
    }

    int vid = (int)strtol(argv[2], nullptr, 16), pid = (int)strtol(argv[3], nullptr, 16);
    std::vector<unsigned int> sizes;
    if(argc > 4) for(char* p = argv[4]; *p; ) { sizes.push_back((unsigned int)strtoul(p, &p, 10)); if(*p) p++; }

    if(vid == 0 && pid == 0) found.push_back(new Simulated()); else detect(vid, pid);

    std::vector<Lit> lit;
    {
        std::lock_guard<std::mutex> lock(found_mutex);
        for(RGBController* c : found)
        {
            int m = pick_mode(c);
            if(m < 0) { say("log\t" + clean(c->GetName()) + " has no mode for colors from outside."); continue; }
            lit.push_back({ c, m, c->GetModeColorMode(m) == MODE_COLORS_MODE_SPECIFIC, {} });
        }
    }
    if(lit.empty())
    {
        std::lock_guard<std::mutex> lock(unlit_mutex);
        if(!unlit.empty())       say("error\tThe " + unlit + " has no lights that can be set.");
        else if(!paired.empty()) say("error\tThe " + paired + " did not answer. Move it to wake it up, and close its maker's program.");
        else                     say("error\tThe device did not answer. Another program may be using its lights.");
        fflush(stdout);
        _exit(2);
    }

    size_t next_size = 0;
    for(Lit& l : lit)
    {
        unsigned int flags = l.c->GetModeFlags(l.mode);
        say("device\t" + clean(l.c->GetName()) + "\t" + (flags & MODE_FLAG_AUTOMATIC_SAVE ? "1" : "0"));
        if(flags & MODE_FLAG_HAS_BRIGHTNESS) l.c->SetModeBrightness(l.mode, l.c->GetModeBrightnessMax(l.mode));
        describe(l, lit.size() > 1 ? l.c->GetName() + " " : "", sizes, next_size);
        l.c->SetActiveMode(l.mode);
        if(!l.whole) l.c->UpdateMode();
    }
    say("ready");

    std::string line;
    while(std::getline(std::cin, line))
    {
        if(!line.empty() && line[0] == 'c') show(lit, line);
        else if(!line.empty() && line[0] == 'p') say("ok");
    }

    /*-----------------------------------------------------*\
    | Some drivers hand the lights back to the device here. |
    | One that gets stuck is not waited for.                |
    \*-----------------------------------------------------*/
    std::thread([&] { for(Lit& l : lit) delete l.c; _exit(0); }).detach();
    std::this_thread::sleep_for(std::chrono::seconds(2));
    _exit(0);
}
