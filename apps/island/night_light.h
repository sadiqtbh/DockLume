// Windows' Night light, for the tile on the island's Brightness page.
//
// Windows has no public call for it. Its own Settings page keeps the state as a
// small record in the registry and Windows acts on that record as it changes,
// so writing the record is what a switch outside Settings has to do. The layout
// is undocumented; anything that does not look like it is left alone.
#pragma once
#include <windows.h>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <thread>
#include <vector>

namespace NightLight {

// -1 until it has been read.
inline std::atomic<int> g_on{-1};
inline std::atomic<int> g_wanted{-1};
inline HANDLE g_wake = nullptr;

constexpr const wchar_t* kKey =
    L"Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\"
    L"default$windows.data.bluelightreduction.bluelightreductionstate\\"
    L"windows.data.bluelightreduction.bluelightreductionstate";

using Bytes = std::vector<uint8_t>;

// The part every full record has: a header, then a second one inside it.
inline bool IsRecord(const Bytes& data) {
    return data.size() >= 41 && data[0] == 0x43 && data[1] == 0x42 && data[15] == 0x2A && data[16] == 0x2B &&
           data[17] == 0x0E && (data[18] == 0x15 || data[18] == 0x13) && data[19] == 0x43 && data[20] == 0x42;
}

inline bool IsOn(const Bytes& data) { return IsRecord(data) && data[18] == 0x15; }

inline void Number(Bytes& out, uint64_t value) {
    for (; value >= 0x80; value >>= 7) out.push_back(static_cast<uint8_t>(value | 0x80));
    out.push_back(static_cast<uint8_t>(value));
}

// The record that switches Night light. "before" may be the short stub Windows
// keeps until Night light is first used. "seconds" is Unix time, "ticks" a FILETIME.
// Empty when "before" is something this does not know.
inline Bytes Switched(const Bytes& before, bool on, uint64_t seconds, uint64_t ticks) {
    Bytes out;
    if (IsRecord(before)) {
        if (IsOn(before) == on) return before;
        out = before;
        // Windows takes only a record newer than the one it knows.
        uint64_t old = 0;
        for (int i = 0; i < 5; ++i) old |= static_cast<uint64_t>(before[10 + i] & 0x7F) << (7 * i);
        Bytes stamp;
        Number(stamp, std::max(seconds, old + 1));
        if (stamp.size() != 5) return {};
        std::copy(stamp.begin(), stamp.end(), out.begin() + 10);
        const bool marked = out[23] == 0x10 && out[24] == 0x00;
        out[18] = on ? 0x15 : 0x13;
        if (on && !marked) out.insert(out.begin() + 23, {0x10, 0x00});
        if (!on && marked) out.erase(out.begin() + 23, out.begin() + 25);
        return out;
    }
    if (before.size() > 20) return {};
    out = {0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06};
    Number(out, seconds);
    out.insert(out.end(), {0x2A, 0x2B, 0x0E, static_cast<uint8_t>(on ? 0x15 : 0x13), 0x43, 0x42, 0x01, 0x00});
    if (on) out.insert(out.end(), {0x10, 0x00});
    out.insert(out.end(), {0xD0, 0x0A, 0x02, 0xC6, 0x14});
    Number(out, ticks);
    out.insert(out.end(), {0x00, 0x00, 0x00, 0x00});
    return IsRecord(out) ? out : Bytes{};
}

inline Bytes Load(HKEY key) {
    DWORD size = 0;
    if (RegQueryValueExW(key, L"Data", nullptr, nullptr, nullptr, &size) != ERROR_SUCCESS || size > 4096) return {};
    Bytes data(size);
    if (RegQueryValueExW(key, L"Data", nullptr, nullptr, data.data(), &size) != ERROR_SUCCESS) return {};
    data.resize(size);
    return data;
}

inline void Write(HKEY key, bool on) {
    FILETIME time = {};
    GetSystemTimeAsFileTime(&time);
    const uint64_t ticks = (static_cast<uint64_t>(time.dwHighDateTime) << 32) | time.dwLowDateTime;
    const Bytes data = Switched(Load(key), on, ticks / 10000000 - 11644473600ULL, ticks);
    if (!data.empty()) {
        RegSetValueExW(key, L"Data", 0, REG_BINARY, data.data(), static_cast<DWORD>(data.size()));
    }
}

// Follows the record, so the tile is right however Night light was switched:
// here, in Windows' quick settings, or by its schedule.
inline void Watch() {
    HANDLE changed = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    for (;;) {
        HKEY key = nullptr;
        if (RegCreateKeyExW(HKEY_CURRENT_USER, kKey, 0, nullptr, 0, KEY_READ | KEY_SET_VALUE, nullptr, &key,
                            nullptr) != ERROR_SUCCESS) {
            Sleep(60000);
            continue;
        }
        for (;;) {
            // Asked for first, so a change between reading and waiting is not lost.
            if (RegNotifyChangeKeyValue(key, FALSE, REG_NOTIFY_CHANGE_LAST_SET, changed, TRUE) != ERROR_SUCCESS) break;
            const int wanted = g_wanted.exchange(-1);
            if (wanted >= 0) Write(key, wanted == 1);
            if (g_wanted.load() < 0) g_on = IsOn(Load(key)) ? 1 : 0;
            HANDLE waits[] = {changed, g_wake};
            if (WaitForMultipleObjects(2, waits, FALSE, INFINITE) == WAIT_FAILED) break;
        }
        RegCloseKey(key);
        Sleep(1000);
    }
}

inline void Start() {
    static std::atomic<bool> started{false};
    if (started.exchange(true)) return;
    g_wake = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    std::thread(Watch).detach();
}

inline void Set(bool on) {
    g_on = on ? 1 : 0;
    g_wanted = on ? 1 : 0;
    if (g_wake) SetEvent(g_wake);
}

}  // namespace NightLight
