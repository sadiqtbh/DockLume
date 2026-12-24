// Screen brightness for the island's Brightness page and pill: DDC/CI for
// desktop monitors, the panel driver or WMI for laptop screens. Windows denies
// the panel driver (\\.\LCD) to apps that do not run as administrator, so on
// most laptops it is WMI, as in the dock (see apps/dock/src/quick.rs). All of
// them are slow, so everything that touches hardware runs on threads of its own
// and the UI only reads atomics.
#pragma once
#include <windows.h>
#include <highlevelmonitorconfigurationapi.h>
#include <oleauto.h>
#include <physicalmonitorenumerationapi.h>
#include <wbemcli.h>
#include <wrl/client.h>

#include <algorithm>
#include <atomic>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

namespace Brightness {

inline std::atomic<bool> g_available{false};
inline std::atomic<bool> g_dragging{false};
inline std::atomic<int> g_percent{0};
inline std::atomic<int> g_wanted{-1};
inline std::atomic<bool> g_refresh{false};
inline std::atomic<ULONGLONG> g_changedAt{0};
// The part of the page under the pointer and the one held down (BrightnessLayout::Part).
inline std::atomic<int> g_hover{0};
inline std::atomic<int> g_pressed{0};
// Set by the painter while something on the page or the pill still moves.
inline std::atomic<bool> g_moving{false};
inline HANDLE g_wake = nullptr;
// The laptop panel's level as WMI reports it, -1 without such a panel.
inline std::atomic<int> g_panel{-1};
// Called on the watching thread when that level changes.
inline std::atomic<void (*)()> g_onPanelChange{nullptr};

inline bool Panel(int* read, int write) {
    HANDLE lcd = CreateFileW(L"\\\\.\\LCD", GENERIC_READ | GENERIC_WRITE,
                             FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (lcd == INVALID_HANDLE_VALUE) return false;
    struct Levels {
        UCHAR policy, ac, dc;
    } levels = {3, static_cast<UCHAR>(write), static_cast<UCHAR>(write)};
    DWORD got = 0;
    bool ok;
    if (read) {
        ok = DeviceIoControl(lcd, 0x230498, nullptr, 0, &levels, sizeof(levels), &got, nullptr) &&
             got >= sizeof(levels);
        if (ok) {
            SYSTEM_POWER_STATUS power = {};
            GetSystemPowerStatus(&power);
            *read = power.ACLineStatus != 0 ? levels.ac : levels.dc;
        }
    } else {
        ok = DeviceIoControl(lcd, 0x23049C, &levels, sizeof(levels), nullptr, 0, &got, nullptr);
    }
    CloseHandle(lcd);
    return ok;
}

// A laptop's own screen through WMI (root\WMI), which needs no administrator
// rights. Each thread keeps its own connection; COM must be initialised there.
class Wmi {
public:
    // 0..100, or -1 when no built-in screen answers.
    int Read() {
        int level = -1;
        if (auto row = First(L"SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")) {
            level = Number(row.Get(), L"CurrentBrightness");
        }
        return level;
    }

    bool Set(int percent) {
        auto row = First(L"SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE");
        if (!row) return false;
        Value path;
        if (FAILED(row->Get(L"__PATH", 0, &path.v, nullptr, nullptr)) || path.v.vt != VT_BSTR) return false;
        Microsoft::WRL::ComPtr<IWbemClassObject> type, signature, input;
        if (FAILED(services_->GetObject(Text(L"WmiMonitorBrightnessMethods").s, 0, nullptr, &type, nullptr)) ||
            FAILED(type->GetMethod(L"WmiSetBrightness", 0, &signature, nullptr)) || !signature ||
            FAILED(signature->SpawnInstance(0, &input))) {
            return false;
        }
        Value timeout, level;
        timeout.v.vt = VT_I4;
        timeout.v.lVal = 1;
        level.v.vt = VT_UI1;
        level.v.bVal = static_cast<BYTE>(percent);
        input->Put(L"Timeout", 0, &timeout.v, 0);
        input->Put(L"Brightness", 0, &level.v, 0);
        return SUCCEEDED(services_->ExecMethod(path.v.bstrVal, Text(L"WmiSetBrightness").s, 0, nullptr,
                                               input.Get(), nullptr, nullptr));
    }

    // Waits for the next change, however it was made (keys, Windows' slider).
    // Returns its level, -1 when `wait` ms passed without one, -2 when Windows
    // does not report changes.
    int Next(long wait) {
        if (!events_) {
            if (!Connect() ||
                FAILED(services_->ExecNotificationQuery(
                    Text(L"WQL").s, Text(L"SELECT * FROM WmiMonitorBrightnessEvent").s,
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, nullptr, &events_))) {
                events_.Reset();
                return -2;
            }
            Secure(events_.Get());
        }
        Microsoft::WRL::ComPtr<IWbemClassObject> event;
        ULONG count = 0;
        const HRESULT result = events_->Next(wait, 1, &event, &count);
        if (FAILED(result)) {
            events_.Reset();
            services_.Reset();
            return -2;
        }
        return count && event ? Number(event.Get(), L"Brightness") : -1;
    }

private:
    struct Text {
        BSTR s;
        explicit Text(const wchar_t* text) : s(SysAllocString(text)) {}
        ~Text() { SysFreeString(s); }
        Text(const Text&) = delete;
    };
    struct Value {
        VARIANT v;
        Value() { VariantInit(&v); }
        ~Value() { VariantClear(&v); }
        Value(const Value&) = delete;
    };

    static void Secure(IUnknown* proxy) {
        CoSetProxyBlanket(proxy, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, nullptr, RPC_C_AUTHN_LEVEL_CALL,
                          RPC_C_IMP_LEVEL_IMPERSONATE, nullptr, EOAC_NONE);
    }

    static int Number(IWbemClassObject* row, const wchar_t* name) {
        Value value;
        if (FAILED(row->Get(name, 0, &value.v, nullptr, nullptr)) ||
            FAILED(VariantChangeType(&value.v, &value.v, 0, VT_I4))) {
            return -1;
        }
        return std::clamp<int>(value.v.lVal, 0, 100);
    }

    bool Connect() {
        if (services_) return true;
        static constexpr CLSID kLocator = {0x4590f811, 0x1d3a, 0x11d0, {0x89, 0x1f, 0x00, 0xaa, 0x00, 0x4b, 0x2e, 0x24}};
        Microsoft::WRL::ComPtr<IWbemLocator> locator;
        if (FAILED(CoCreateInstance(kLocator, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&locator))) ||
            FAILED(locator->ConnectServer(Text(L"ROOT\\WMI").s, nullptr, nullptr, nullptr,
                                          WBEM_FLAG_CONNECT_USE_MAX_WAIT, nullptr, nullptr, &services_))) {
            services_.Reset();
            return false;
        }
        Secure(services_.Get());
        return true;
    }

    Microsoft::WRL::ComPtr<IWbemClassObject> First(const wchar_t* query) {
        Microsoft::WRL::ComPtr<IWbemClassObject> row;
        if (!Connect()) return row;
        Microsoft::WRL::ComPtr<IEnumWbemClassObject> rows;
        HRESULT result = services_->ExecQuery(Text(L"WQL").s, Text(query).s,
                                              WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, nullptr, &rows);
        if (SUCCEEDED(result)) {
            // The list of results is a connection of its own.
            Secure(rows.Get());
            ULONG count = 0;
            result = rows->Next(5000, 1, &row, &count);
        }
        // Start afresh next time: the service may have been restarted.
        if (FAILED(result)) services_.Reset();
        return row;
    }

    Microsoft::WRL::ComPtr<IWbemServices> services_;
    Microsoft::WRL::ComPtr<IEnumWbemClassObject> events_;
};

// A screen whose brightness can be set.
struct Screen {
    std::wstring name;  // its own name; empty when it has none
    bool panel = false;  // the laptop's own screen
    std::wstring device;  // \\.\DISPLAY1
    DWORD index = 0;  // among the monitors behind that device
    int percent = 0;
};

inline std::mutex g_screensLock;
inline std::vector<Screen> g_screens;
// The screen the page sets, by its place in g_screens; -1 is all of them.
inline std::atomic<int> g_selected{-1};

// What Windows knows of the monitor behind a device: its name, and whether it
// is the laptop's own.
inline void Describe(const std::wstring& device, std::wstring* name, bool* internal) {
    UINT32 paths = 0, modes = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &paths, &modes) != ERROR_SUCCESS) return;
    std::vector<DISPLAYCONFIG_PATH_INFO> path(paths);
    std::vector<DISPLAYCONFIG_MODE_INFO> mode(modes);
    if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &paths, path.data(), &modes, mode.data(), nullptr) != ERROR_SUCCESS) return;
    for (UINT32 i = 0; i < paths; ++i) {
        DISPLAYCONFIG_SOURCE_DEVICE_NAME source = {};
        source.header = {DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, sizeof(source), path[i].sourceInfo.adapterId,
                         path[i].sourceInfo.id};
        if (DisplayConfigGetDeviceInfo(&source.header) != ERROR_SUCCESS || device != source.viewGdiDeviceName) continue;
        DISPLAYCONFIG_TARGET_DEVICE_NAME target = {};
        target.header = {DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, sizeof(target), path[i].targetInfo.adapterId,
                         path[i].targetInfo.id};
        if (DisplayConfigGetDeviceInfo(&target.header) != ERROR_SUCCESS) continue;
        *name = target.monitorFriendlyDeviceName;
        const auto technology = target.outputTechnology;
        *internal = technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL ||
                    technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED ||
                    technology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS;
        return;
    }
}

// Goes through the DDC/CI monitors, the main screen first. Without "only" each
// is read into "found"; with it, that one is set to "write", or every one when
// its device is empty. "skipPanel" leaves the laptop's own screen out.
inline bool Monitors(std::vector<Screen>* found, const Screen* only, int write, bool skipPanel) {
    std::vector<HMONITOR> handles;
    EnumDisplayMonitors(
        nullptr, nullptr,
        [](HMONITOR monitor, HDC, LPRECT, LPARAM param) -> BOOL {
            reinterpret_cast<std::vector<HMONITOR>*>(param)->push_back(monitor);
            return TRUE;
        },
        reinterpret_cast<LPARAM>(&handles));
    bool ok = false;
    for (int primary = 1; primary >= 0; --primary) {
        for (HMONITOR monitor : handles) {
            MONITORINFOEXW info = {};
            info.cbSize = sizeof(info);
            if (!GetMonitorInfoW(monitor, &info) || ((info.dwFlags & MONITORINFOF_PRIMARY) != 0) != (primary == 1)) continue;
            if (only && !only->device.empty() && only->device != info.szDevice) continue;
            std::wstring name;
            bool internal = false;
            if (found || skipPanel) Describe(info.szDevice, &name, &internal);
            if (internal && skipPanel) continue;
            DWORD count = 0;
            if (!GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &count) || !count) continue;
            std::vector<PHYSICAL_MONITOR> physical(count);
            if (!GetPhysicalMonitorsFromHMONITOR(monitor, count, physical.data())) continue;
            for (DWORD i = 0; i < count; ++i) {
                if (only && !only->device.empty() && only->index != i) continue;
                DWORD low = 0, now = 0, high = 0;
                if (!GetMonitorBrightness(physical[i].hPhysicalMonitor, &low, &now, &high) || high <= low) continue;
                if (found) {
                    found->push_back({name, false, info.szDevice, i, static_cast<int>((now - low) * 100 / (high - low))});
                    ok = true;
                } else if (SetMonitorBrightness(physical[i].hPhysicalMonitor,
                                                low + (high - low) * static_cast<DWORD>(write) / 100)) {
                    ok = true;
                }
            }
            DestroyPhysicalMonitors(count, physical.data());
        }
    }
    return ok;
}

// How many screens can be set, and what to call the chosen one.
struct Choice {
    int count = 0;
    int selected = -1;
    bool panel = false;
    std::wstring name;
};
inline Choice Chosen() {
    std::lock_guard lock(g_screensLock);
    Choice choice;
    choice.count = static_cast<int>(g_screens.size());
    choice.selected = choice.count == 1 ? 0 : g_selected.load();
    if (choice.selected >= 0 && choice.selected < choice.count) {
        choice.name = g_screens[choice.selected].name;
        choice.panel = g_screens[choice.selected].panel;
    }
    return choice;
}

// On to the next screen; after the last one, all of them together.
inline void NextScreen() {
    std::lock_guard lock(g_screensLock);
    const int count = static_cast<int>(g_screens.size());
    if (count < 2) return;
    const int next = g_selected.load() + 1 < count ? g_selected.load() + 1 : -1;
    g_selected = next;
    g_percent = g_screens[next < 0 ? 0 : next].percent;
}

// Takes a level the laptop's screen reported.
inline void Publish(int level) {
    const int before = g_panel.exchange(level);
    if (level < 0) return;
    // While the slider is used it leads, and late reports would make it jump.
    bool shown = true;
    {
        std::lock_guard lock(g_screensLock);
        const int selected = g_selected.load();
        if (!g_screens.empty() && g_screens[0].panel) g_screens[0].percent = level;
        shown = selected < 0 || (selected < static_cast<int>(g_screens.size()) && g_screens[selected].panel);
    }
    if (shown && g_wanted.load() < 0 && !g_dragging.load() && GetTickCount64() - g_changedAt.load() > 1500) g_percent = level;
    g_available = true;
    if (before != level) {
        if (auto notify = g_onPanelChange.load()) notify();
    }
}

// Follows the laptop's screen, so the island shows a change the moment a
// brightness key is pressed.
inline void Watch() {
    CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    Wmi wmi;
    for (;;) {
        const int level = wmi.Read();
        Publish(level);
        if (level < 0) {
            // No built-in screen (a desktop, a closed lid) or WMI is not up yet.
            Sleep(GetTickCount64() < 300000 ? 5000 : 60000);
            continue;
        }
        // Read again now and then, in case a report was missed.
        const ULONGLONG until = GetTickCount64() + 30000;
        while (GetTickCount64() < until) {
            const int next = wmi.Next(10000);
            if (next >= 0) {
                Publish(next);
            } else if (next == -2) {
                // Without reports, look twice a second.
                Sleep(500);
                break;
            }
        }
    }
}

inline void Worker() {
    CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    Wmi wmi;
    auto read = [&wmi] {
        std::vector<Screen> screens;
        int level = 0;
        if (Panel(&level, 0) || (level = wmi.Read()) >= 0) {
            Screen panel;
            panel.panel = true;
            panel.percent = level;
            screens.push_back(panel);
        }
        Monitors(&screens, nullptr, 0, !screens.empty());
        if (screens.empty()) return;
        std::lock_guard lock(g_screensLock);
        // Screens come and go; one that was chosen by its place no longer is.
        if (screens.size() != g_screens.size()) g_selected = -1;
        g_screens = std::move(screens);
        const int selected = g_selected.load();
        if (g_wanted.load() < 0 && !g_dragging.load()) g_percent = g_screens[selected < 0 ? 0 : selected].percent;
        g_available = true;
    };
    auto write = [&wmi](int percent) {
        std::vector<Screen> targets;
        bool panel = false;
        {
            std::lock_guard lock(g_screensLock);
            const int selected = g_selected.load();
            for (int i = 0; i < static_cast<int>(g_screens.size()); ++i) {
                if (selected >= 0 && i != selected) continue;
                g_screens[i].percent = percent;
                panel |= g_screens[i].panel;
                targets.push_back(g_screens[i]);
            }
        }
        if (panel && !Panel(nullptr, percent)) wmi.Set(percent);
        for (const Screen& each : targets) {
            if (!each.panel) Monitors(nullptr, &each, percent, false);
        }
    };
    read();
    for (;;) {
        // A screen that did not answer at sign-in may do so later.
        if (WaitForSingleObject(g_wake, g_available ? INFINITE : 60000) == WAIT_TIMEOUT) {
            read();
            continue;
        }
        for (;;) {
            // Only the newest request matters while a slider is being dragged.
            const int wanted = g_wanted.exchange(-1);
            if (wanted < 0) break;
            g_changedAt = GetTickCount64();
            write(wanted);
            g_changedAt = GetTickCount64();
        }
        if (g_refresh.exchange(false)) read();
    }
}

inline void Start() {
    static std::atomic<bool> started{false};
    if (started.exchange(true)) return;
    g_wake = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    std::thread(Worker).detach();
    std::thread(Watch).detach();
}

inline void Set(int percent) {
    percent = percent < 0 ? 0 : percent > 100 ? 100 : percent;
    g_percent = percent;
    g_wanted = percent;
    if (g_wake) SetEvent(g_wake);
}

// Picks up changes made with the monitor's own buttons.
inline void Refresh() {
    static std::atomic<ULONGLONG> last{0};
    const ULONGLONG now = GetTickCount64();
    if (now - last.load() < 4000 || now - g_changedAt.load() < 4000) return;
    last = now;
    g_refresh = true;
    if (g_wake) SetEvent(g_wake);
}

}  // namespace Brightness

// The page's layout, shared by the painter and the hit test. Whole numbers, in
// the expanded island's own units (380 x 184, the page dots at the right edge).
namespace BrightnessLayout {
constexpr float kLeft = 24.0f;
constexpr float kRight = 34.0f;  // clear of the page dots
constexpr float kHeadTop = 17.0f;
constexpr float kSliderTop = 68.0f;
constexpr float kSliderHeight = 42.0f;
// How far the grip sits from the end of the filled part.
constexpr float kGrip = 13.0f;
constexpr float kRowTop = 122.0f;
constexpr float kRowHeight = 38.0f;
constexpr float kGap = 10.0f;
// Space between the preset rail and the selected part inside it.
constexpr float kPresetPad = 3.0f;
constexpr int kPresets[] = {25, 50, 75, 100};
constexpr const wchar_t* kPresetNames[] = {L"Night", L"Indoor", L"Day", L"Max"};

enum Part { kNone, kSlider, kNightLight, kScreen, kPreset, kParts = kPreset + 4 };

// Right end of the filled part, from the page's left edge.
inline float FillEnd(float percent, float width) {
    return kLeft + kSliderHeight + (width - kLeft - kRight - kSliderHeight) * percent / 100.0f;
}
inline int PercentAt(float x, float width) {
    const float from = FillEnd(0.0f, width) - kGrip, to = FillEnd(100.0f, width) - kGrip;
    const float t = to > from ? (x - from) / (to - from) : 0.0f;
    return static_cast<int>(t <= 0.0f ? 0.0f : t >= 1.0f ? 100.0f : t * 100.0f + 0.5f);
}
// The preset rail, then the round Night light button at the end of the row.
inline float NightLeft(float width) { return width - kRight - kRowHeight; }
inline float RailRight(float width) { return NightLeft(width) - kGap; }
inline float PresetWidth(float width) { return (RailRight(width) - kLeft - kPresetPad * 2.0f) / 4.0f; }
inline float PresetLeft(int index, float width) {
    return kLeft + kPresetPad + PresetWidth(width) * static_cast<float>(index);
}
// "screens" is how many can be set: with one there is nothing to choose.
inline int PartAt(float x, float y, float width, int screens) {
    if (y >= kSliderTop - 5.0f && y <= kSliderTop + kSliderHeight + 5.0f) {
        return x >= kLeft - 6.0f && x <= width - kRight + 6.0f ? kSlider : kNone;
    }
    if (screens > 1 && y >= kHeadTop && y < kSliderTop - 5.0f && x >= kLeft - 6.0f && x < width * 0.6f) return kScreen;
    if (y < kRowTop || y > kRowTop + kRowHeight) return kNone;
    if (x >= NightLeft(width) && x <= width - kRight) return kNightLight;
    for (int i = 0; i < 4; ++i) {
        const float left = PresetLeft(i, width);
        if (x >= left && x < left + PresetWidth(width)) return kPreset + i;
    }
    return kNone;
}
}  // namespace BrightnessLayout
