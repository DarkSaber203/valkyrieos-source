#!/usr/bin/env python3
"""Generate the ValkyrieOS sound theme.

Every sound is synthesised here from sine partials and noise, so the whole set is original and
shares one voice: glass bells in D major with a little air around them.

    python3 tools/make-sounds.py            # rewrites iso/airootfs/usr/share/sounds/valkyrieos

Needs numpy. The ISO build does not run this; the generated files are part of the project.
"""

import sys
import wave
import zlib
from pathlib import Path

import numpy as np

RATE = 48000
OUT = Path(__file__).resolve().parent.parent / "iso/airootfs/usr/share/sounds/valkyrieos"

# D major, the notes the set is built from.
NOTES = {}
for octave in range(2, 8):
    for name, semitone in zip(
        ["C", "Cs", "D", "Ds", "E", "F", "Fs", "G", "Gs", "A", "As", "B"], range(12)
    ):
        NOTES[f"{name}{octave}"] = 440.0 * 2 ** ((semitone - 9) / 12 + (octave - 4))

rng = np.random.default_rng(0)


def seconds(length):
    return np.arange(int(length * RATE)) / RATE


class Sound:
    """A stereo canvas that voices are added to."""

    def __init__(self, length):
        self.data = np.zeros((int(length * RATE), 2))

    def add(self, mono, at=0.0, pan=0.0, gain=1.0):
        start = int(at * RATE)
        mono = mono[: max(0, len(self.data) - start)]
        angle = (pan + 1) * np.pi / 4
        self.data[start : start + len(mono), 0] += mono * np.cos(angle) * gain
        self.data[start : start + len(mono), 1] += mono * np.sin(angle) * gain

    def wide(self, make, note, at=0.0, gain=1.0, spread=0.0016, **options):
        """The same voice slightly detuned on each side."""
        self.add(make(note * (1 - spread), **options), at, -0.7, gain)
        self.add(make(note * (1 + spread), **options), at, 0.7, gain)


def envelope(t, attack, decay):
    return np.minimum(t / max(attack, 1e-4), 1.0) * np.exp(-t / decay)


def bell(f, length=1.2, decay=0.35, attack=0.004, bright=1.0):
    t = seconds(length)
    out = np.zeros_like(t)
    # (frequency ratio, level, how quickly it dies compared with the fundamental)
    for ratio, level, life in [(1, 1.0, 1.0), (2.0, 0.28, 0.6), (3.01, 0.14, 0.4), (4.17, 0.08, 0.25), (5.43, 0.04, 0.18)]:
        if f * ratio > 15000:
            continue
        level = level if ratio == 1 else level * bright
        out += level * np.sin(2 * np.pi * f * ratio * t) * envelope(t, attack, decay * life)
    return out


def glass(f, length=0.5, decay=0.11, attack=0.001):
    t = seconds(length)
    out = np.zeros_like(t)
    for ratio, level, life in [(1, 1.0, 1.0), (2.76, 0.32, 0.45), (5.40, 0.12, 0.22)]:
        if f * ratio > 16000:
            continue
        out += level * np.sin(2 * np.pi * f * ratio * t) * envelope(t, attack, decay * life)
    return out


def pad(f, length=2.0, attack=0.5, release=0.9):
    t = seconds(length)
    shape = np.minimum(t / attack, 1.0) * np.minimum((length - t) / release, 1.0)
    shape = np.clip(shape, 0, 1) ** 1.6
    out = np.zeros_like(t)
    for detune in (-0.0035, 0.0, 0.0041):
        g = f * (1 + detune)
        out += np.sin(2 * np.pi * g * t) + 0.22 * np.sin(2 * np.pi * 2 * g * t) + 0.06 * np.sin(2 * np.pi * 3 * g * t)
    return out / 3 * shape


def sweep(f0, f1, length, decay=None, attack=0.005):
    """A sine that slides from one pitch to another."""
    t = seconds(length)
    f = f0 * (f1 / f0) ** (t / length)
    phase = 2 * np.pi * np.cumsum(f) / RATE
    shape = envelope(t, attack, decay or length / 3)
    return np.sin(phase) * shape * np.minimum((length - t) / 0.01, 1.0)


def air(f0, f1, length, q=2.5):
    """Noise through a moving band-pass: a breath or a whoosh."""
    n = int(length * RATE)
    noise = rng.standard_normal(n)
    centre = f0 * (f1 / f0) ** (np.arange(n) / n)
    k = 2 * np.sin(np.pi * np.minimum(centre, RATE / 6) / RATE)
    low = band = 0.0
    out = np.empty(n)
    for i in range(n):
        low += k[i] * band
        high = noise[i] - low - band / q
        band += k[i] * high
        out[i] = band
    shape = np.sin(np.pi * np.arange(n) / n) ** 2
    out *= shape
    return out / max(np.abs(out).max(), 1e-9)


def tick(f=2400, length=0.05):
    t = seconds(length)
    body = np.sin(2 * np.pi * f * t) * envelope(t, 0.0008, 0.008)
    edge = rng.standard_normal(len(t)) * envelope(t, 0.0002, 0.0015)
    return body + 0.25 * edge


def thud(f=90, length=0.25):
    return sweep(f * 1.8, f, length, decay=0.07, attack=0.002)


def reverb(data, size, wet):
    """Convolution with decaying noise, different on each side."""
    if wet <= 0:
        return data
    n = int(size * RATE)
    t = np.arange(n) / RATE
    tail = len(data) + n
    out = np.zeros((tail, 2))
    out[: len(data)] = data
    for side in range(2):
        impulse = rng.standard_normal(n) * np.exp(-t / (size / 4.5))
        # Soften the top so the room sounds warm.
        impulse = np.convolve(impulse, np.ones(6) / 6, mode="same")
        impulse[: int(0.012 * RATE)] = 0
        impulse /= np.sqrt(np.sum(impulse**2))
        length = 1 << int(np.ceil(np.log2(tail)))
        echo = np.fft.irfft(np.fft.rfft(data[:, side], length) * np.fft.rfft(impulse, length), length)[:tail]
        out[:, side] += wet * echo
    return out


def finish(sound, peak_db, room=0.6, wet=0.16):
    data = reverb(sound.data, room, wet)
    data -= data.mean(axis=0)
    data *= 10 ** (peak_db / 20) / max(np.abs(data).max(), 1e-9)
    # Trim the silent end, then fade the edges so nothing clicks.
    loud = np.nonzero(np.abs(data).max(axis=1) > 10 ** (-58 / 20))[0]
    data = data[: min(len(data), (loud[-1] if len(loud) else 0) + int(0.03 * RATE))]
    head, tail = int(0.001 * RATE), min(int(0.03 * RATE), len(data))
    data[:head] *= np.linspace(0, 1, head)[:, None]
    data[-tail:] *= np.linspace(1, 0, tail)[:, None]
    return data


def chime(notes, step, length=1.2, decay=0.35, voice=bell, tail=1.0, gains=None):
    """Notes one after another."""
    s = Sound(step * len(notes) + length + tail)
    for i, name in enumerate(notes):
        gain = gains[i] if gains else 1.0
        s.wide(voice, NOTES[name], at=i * step, gain=gain, length=length, decay=decay)
    return s


# ---- The sounds. Each returns (canvas, peak in dBFS, room seconds, wet).


def desktop_login():
    s = Sound(3.6)
    for name, gain in [("D3", 0.55), ("A3", 0.4), ("Fs4", 0.28), ("E5", 0.12)]:
        s.wide(pad, NOTES[name], gain=gain, spread=0.002, length=2.9, attack=0.8, release=1.4)
    s.add(air(500, 5200, 1.1), at=0.0, gain=0.07)
    for i, name in enumerate(["A4", "D5", "Fs5", "A5", "D6"]):
        s.wide(bell, NOTES[name], at=0.35 + i * 0.13, gain=0.5 + 0.1 * i, length=2.0, decay=0.6)
    s.wide(glass, NOTES["A6"], at=1.15, gain=0.18, length=0.8, decay=0.3)
    return s, -5, 1.8, 0.28


def desktop_logout():
    s = Sound(2.4)
    for name, gain in [("D3", 0.4), ("A3", 0.25)]:
        s.wide(pad, NOTES[name], gain=gain, length=1.9, attack=0.15, release=1.4)
    for i, name in enumerate(["D6", "A5", "Fs5", "D5"]):
        s.wide(bell, NOTES[name], at=i * 0.15, gain=0.7 - 0.07 * i, length=1.5, decay=0.45)
    return s, -7, 1.5, 0.26


def system_shutdown():
    s = Sound(2.6)
    for name, gain in [("D2", 0.6), ("D3", 0.4), ("A3", 0.2)]:
        s.wide(pad, NOTES[name], gain=gain, length=2.2, attack=0.05, release=1.8)
    for i, name in enumerate(["A5", "D5", "A4", "D4"]):
        s.wide(bell, NOTES[name], at=i * 0.2, gain=0.65, length=1.6, decay=0.5, bright=0.6)
    s.add(air(2600, 180, 1.4), at=0.2, gain=0.08)
    return s, -7, 1.7, 0.28


def system_restart():
    s = chime(["D5", "A4", "D5", "A5"], 0.13, length=1.1, decay=0.35)
    s.add(air(300, 3500, 0.7), gain=0.08)
    return s, -8, 1.2, 0.24


def suspend_start():
    s = chime(["Fs5", "D5", "A4"], 0.17, length=1.0, decay=0.3)
    s.add(air(1800, 250, 0.8), gain=0.07)
    return s, -12, 1.2, 0.3


def suspend_resume():
    s = chime(["A4", "D5", "Fs5"], 0.1, length=0.9, decay=0.28)
    s.add(air(250, 2400, 0.5), gain=0.07)
    return s, -10, 1.0, 0.24


def screen_lock():
    s = Sound(0.8)
    s.wide(glass, NOTES["A5"], length=0.35, decay=0.09)
    s.wide(glass, NOTES["D5"], at=0.085, length=0.45, decay=0.12)
    s.add(thud(95), at=0.09, gain=0.7)
    return s, -10, 0.5, 0.14


def screen_unlock():
    s = Sound(1.2)
    s.wide(glass, NOTES["D5"], length=0.3, decay=0.08)
    for i, name in enumerate(["A5", "D6"]):
        s.wide(bell, NOTES[name], at=0.07 + i * 0.075, length=0.8, decay=0.24)
    return s, -9, 0.8, 0.2


def audio_volume_change():
    s = Sound(0.18)
    s.add(glass(NOTES["D6"], 0.15, 0.035))
    return s, -13, 0.12, 0.05


def message_new_instant():
    s = chime(["Fs5", "D6"], 0.095, length=0.9, decay=0.24, tail=0.3)
    return s, -9, 0.9, 0.2


def message():
    s = chime(["A5", "E6"], 0.09, length=0.7, decay=0.18, tail=0.2)
    return s, -12, 0.7, 0.18


def message_new_email():
    s = chime(["D5", "A5", "Fs6"], 0.085, length=0.9, decay=0.22, tail=0.3)
    return s, -10, 0.9, 0.2


def bell_sound():
    s = chime(["B5"], 0.0, length=0.8, decay=0.2, tail=0.1)
    return s, -11, 0.5, 0.14


def dialog_information():
    s = chime(["D6", "A5"], 0.11, length=0.7, decay=0.2, tail=0.2)
    return s, -11, 0.7, 0.18


def dialog_question():
    s = chime(["A5", "B5", "E6"], 0.1, length=0.7, decay=0.18, tail=0.2)
    return s, -11, 0.7, 0.18


def dialog_warning():
    s = Sound(1.2)
    for i in range(2):
        s.wide(bell, NOTES["B4"], at=i * 0.17, length=0.7, decay=0.17)
        s.wide(bell, NOTES["F5"], at=i * 0.17, gain=0.55, length=0.7, decay=0.17)
    return s, -8, 0.7, 0.18


def dialog_error():
    s = Sound(1.0)
    s.add(thud(110, 0.3), gain=1.0)
    for at, name in [(0.0, "Ds4"), (0.13, "D4")]:
        s.wide(bell, NOTES[name], at=at, length=0.6, decay=0.16, bright=1.8)
        s.wide(bell, NOTES["A3"], at=at, gain=0.6, length=0.6, decay=0.14)
    return s, -7, 0.5, 0.14


def complete():
    s = chime(["D5", "Fs5", "A5", "D6"], 0.075, length=1.1, decay=0.3, tail=0.4)
    s.wide(glass, NOTES["A6"], at=0.33, gain=0.2, length=0.6, decay=0.2)
    return s, -8, 1.1, 0.22


def alarm_clock_elapsed():
    s = Sound(3.2)
    for burst in range(3):
        for i, name in enumerate(["D6", "A5", "D6", "Fs6"]):
            s.wide(bell, NOTES[name], at=burst * 0.9 + i * 0.12, length=0.6, decay=0.16)
    return s, -5, 0.8, 0.16


def device_added():
    s = Sound(0.7)
    s.wide(glass, NOTES["D5"], length=0.3, decay=0.09)
    s.wide(glass, NOTES["A5"], at=0.11, length=0.45, decay=0.13)
    s.add(tick(1500), gain=0.35)
    return s, -10, 0.55, 0.14


def device_removed():
    s = Sound(0.7)
    s.wide(glass, NOTES["A5"], length=0.3, decay=0.09)
    s.wide(glass, NOTES["D5"], at=0.11, length=0.45, decay=0.13)
    s.add(tick(1100), at=0.11, gain=0.35)
    return s, -11, 0.55, 0.14


def power_plug():
    s = Sound(1.0)
    s.add(sweep(220, 880, 0.28, decay=0.2), gain=0.45)
    s.wide(bell, NOTES["A5"], at=0.2, length=0.7, decay=0.2)
    return s, -11, 0.7, 0.18


def power_unplug():
    s = Sound(0.9)
    s.add(sweep(880, 220, 0.28, decay=0.18), gain=0.45)
    s.wide(bell, NOTES["D4"], at=0.2, gain=0.8, length=0.6, decay=0.16)
    return s, -12, 0.6, 0.16


def battery_low():
    s = chime(["A5", "E5"], 0.18, length=0.8, decay=0.22, tail=0.2)
    return s, -8, 0.7, 0.18


def battery_caution():
    s = Sound(1.4)
    for i, name in enumerate(["F5", "B4", "F5", "B4"]):
        s.wide(bell, NOTES[name], at=i * 0.15, length=0.6, decay=0.15, bright=1.5)
    return s, -6, 0.6, 0.16


def battery_full():
    s = chime(["A4", "D5", "A5"], 0.11, length=0.9, decay=0.26, tail=0.3)
    return s, -12, 0.9, 0.2


def network_connected():
    s = chime(["A5", "D6", "Fs6"], 0.065, length=0.45, decay=0.11, voice=glass, tail=0.2)
    return s, -14, 0.6, 0.18


def network_lost():
    s = chime(["Fs6", "D6", "Gs5"], 0.075, length=0.45, decay=0.11, voice=glass, tail=0.2)
    return s, -14, 0.6, 0.18


def screen_capture():
    s = Sound(0.35)
    s.add(tick(1300, 0.06), gain=1.0)
    s.add(air(3000, 5200, 0.09), at=0.012, gain=0.5)
    s.add(tick(900, 0.06), at=0.11, gain=0.8)
    return s, -10, 0.25, 0.1


def trash_empty():
    s = Sound(0.9)
    s.add(air(2600, 300, 0.5, q=1.2), gain=0.7)
    for i in range(14):
        at = 0.04 + i * 0.026 + rng.uniform(0, 0.012)
        s.add(glass(rng.uniform(900, 3400), 0.09, 0.016), at=at, pan=rng.uniform(-0.6, 0.6), gain=0.3 * (1 - i / 18))
    return s, -12, 0.5, 0.14


def gamemode_on():
    s = Sound(1.5)
    s.add(sweep(110, 880, 0.42, decay=0.5, attack=0.1), gain=0.35)
    s.add(air(300, 6000, 0.45), gain=0.2)
    for name in ["D5", "A5", "D6"]:
        s.wide(bell, NOTES[name], at=0.38, length=0.9, decay=0.26, bright=1.6)
    s.add(thud(80, 0.35), at=0.38, gain=0.8)
    return s, -7, 0.9, 0.2


def gamemode_off():
    s = Sound(1.0)
    s.add(sweep(880, 140, 0.4, decay=0.25), gain=0.4)
    s.add(air(4000, 300, 0.4), gain=0.15)
    s.wide(bell, NOTES["D4"], at=0.28, length=0.6, decay=0.18)
    return s, -10, 0.6, 0.16


SOUNDS = {
    "desktop-login": desktop_login,
    "desktop-logout": desktop_logout,
    "system-shutdown": system_shutdown,
    "system-restart": system_restart,
    "suspend-start": suspend_start,
    "suspend-resume": suspend_resume,
    "screen-lock": screen_lock,
    "screen-unlock": screen_unlock,
    "audio-volume-change": audio_volume_change,
    "message-new-instant": message_new_instant,
    "message-new-email": message_new_email,
    "message": message,
    "bell": bell_sound,
    "dialog-information": dialog_information,
    "dialog-question": dialog_question,
    "dialog-warning": dialog_warning,
    "dialog-error": dialog_error,
    "complete": complete,
    "alarm-clock-elapsed": alarm_clock_elapsed,
    "device-added": device_added,
    "device-removed": device_removed,
    "power-plug": power_plug,
    "power-unplug": power_unplug,
    "battery-low": battery_low,
    "battery-caution": battery_caution,
    "battery-full": battery_full,
    "network-connectivity-established": network_connected,
    "network-connectivity-lost": network_lost,
    "screen-capture": screen_capture,
    "trash-empty": trash_empty,
    "gamemode-on": gamemode_on,
    "gamemode-off": gamemode_off,
}


def write(path, data):
    dither = (rng.random(data.shape) - rng.random(data.shape)) / 32768
    samples = (np.clip(data + dither, -1, 1) * 32767).astype("<i2")
    with wave.open(str(path), "wb") as f:
        f.setnchannels(2)
        f.setsampwidth(2)
        f.setframerate(RATE)
        f.writeframes(samples.tobytes())


def main():
    global rng
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else OUT
    (out / "stereo").mkdir(parents=True, exist_ok=True)
    total = 0
    for name, make in SOUNDS.items():
        # Seeded by name, so regenerating one sound does not change the others.
        rng = np.random.default_rng(zlib.crc32(name.encode()))
        sound, peak, room, wet = make()
        data = finish(sound, peak, room, wet)
        write(out / "stereo" / f"{name}.wav", data)
        total += len(data) / RATE
        print(f"{name:34} {len(data) / RATE:5.2f} s  peak {peak} dBFS")
    (out / "index.theme").write_text(
        "[Sound Theme]\n"
        "Name=ValkyrieOS\n"
        "Comment=Nordic glass and chime\n"
        "Inherits=freedesktop\n"
        "Directories=stereo\n\n"
        "[stereo]\n"
        "OutputProfile=stereo\n"
    )
    print(f"{len(SOUNDS)} sounds, {total:.1f} s")


if __name__ == "__main__":
    main()
