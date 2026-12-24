// Turns what Windows reports about the playing song into a steady position.
//
// A player's Position() is only right together with the moment it was written
// (LastUpdatedTime). Some players, Spotify among them, rewrite that moment
// without moving Position(), so the pair is trusted only when Position() itself
// changes. Between changes the position is counted on from the last good one.
#pragma once
#include <cstdint>
#include <string>

struct MediaClock {
    static constexpr int64_t kTicksPerMs = 10000;
    static constexpr int64_t kMaxAge = 6LL * 3600 * 1000 * kTicksPerMs;

    std::wstring track;
    int64_t raw = -1;          // Position() at the last reading
    bool playing = false;
    int64_t position = 0;      // song position at `at`, in 100 ns ticks
    int64_t at = 0;            // GetTickCount64() of `position`, in ms

    int64_t Predict(int64_t nowMs) const {
        return playing ? position + (nowMs - at) * kTicksPerMs : position;
    }

    // `age` is now minus LastUpdatedTime, in ticks. `end` is 0 when unknown.
    void Read(const std::wstring& newTrack, int64_t rawPos, int64_t age,
              bool isPlaying, int64_t end, int64_t nowMs) {
        const int64_t trusted = (isPlaying && age > 0 && age < kMaxAge) ? age : 0;
        const bool newSong = newTrack != track || raw < 0;
        // Past the end with the same Position(): the song started over.
        const bool wrapped = !newSong && end > 0 && Predict(nowMs) > end;

        int64_t next;
        if (newSong || rawPos != raw || wrapped) {
            next = rawPos + trusted;
        } else if (isPlaying != playing) {
            // Paused or resumed with nothing new from the player: carry on
            // from where our own count stands.
            next = Predict(nowMs);
        } else {
            return;
        }
        if (end > 0 && next > end) next = end;

        track = newTrack;
        raw = rawPos;
        playing = isPlaying;
        position = next;
        at = nowMs;
    }
};
