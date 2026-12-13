"""Generate the Place Me explainer voiceover with local Kokoro TTS.

Reads script.txt (one sentence per line), synthesizes each line with the
af_heart voice, and writes a single voice.wav plus measured timing JSON:

  sentences.json  [{"text", "start", "end"}]  in final-mix seconds
  words.json      [{"word", "start", "end"}]  in final-mix seconds,
                  interpolated inside each sentence by character offset
                  (create_timed returned no phoneme timings on this build,
                  so word times are proportional, not acoustic)

Mix layout: 0.5s lead silence, 0.25s between sentences, 0.5s trailing.

Run with the throwaway venv (see docs/superpowers/specs/2026-12-13-promo-explainer-design.md):

  /tmp/hf-tts-venv/bin/python promo/voice/generate_voice.py
"""
import json
import wave
from pathlib import Path

HERE = Path(__file__).parent
MODEL = "/tmp/hf-tts/kokoro-v1.0.onnx"
VOICES = "/tmp/hf-tts/voices-v1.0.bin"
VOICE = "af_heart"
LEAD, PAUSE, TRAIL = 0.5, 0.25, 0.5


def build_mix_plan(durations, lead=LEAD, pause=PAUSE, trail=TRAIL):
    """Sentence windows [(start, end)] in mix time for raw durations."""
    plan, t = [], lead
    for d in durations:
        plan.append((t, t + d))
        t += d + pause
    return plan


def word_windows(text, start, duration):
    """Split a sentence into word windows proportional to character offset."""
    words = text.split()
    if not words:
        return []
    total = len(text)
    out, pos = [], 0
    for w in words:
        idx = text.index(w, pos)
        out.append(
            {
                "word": w.strip(",."),
                "start": round(start + duration * idx / total, 3),
                "end": round(start + duration * (idx + len(w)) / total, 3),
            }
        )
        pos = idx + len(w)
    return out


def read_wav(path):
    with wave.open(str(path), "rb") as wf:
        frames = wf.readframes(wf.getnframes())
        return wf.getframerate(), wf.getnchannels(), wf.getsampwidth(), frames


def write_wav(path, rate, channels, width, frames):
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(channels)
        wf.setsampwidth(width)
        wf.setframerate(rate)
        wf.writeframes(frames)


def main():
    import numpy as np
    import soundfile as sf
    from kokoro_onnx import Kokoro

    lines = [ln.strip() for ln in (HERE / "script.txt").read_text().splitlines() if ln.strip()]
    kokoro = Kokoro(MODEL, VOICES)
    assert VOICE in kokoro.get_voices(), f"voice {VOICE} not in {kokoro.get_voices()}"

    chunks = []  # (text, float32 samples, sr)
    for line in lines:
        samples, sr = kokoro.create(line, voice=VOICE, speed=1.0, lang="en-us")
        chunks.append((line, np.asarray(samples, dtype=np.float32), sr))

    rate = chunks[0][2]
    durations = [len(s) / rate for _, s, _ in chunks]
    plan = build_mix_plan(durations)

    # Assemble: lead silence + sentences with pauses + trailing silence.
    parts = [np.zeros(int(LEAD * rate), dtype=np.float32)]
    for i, (_, samples, _) in enumerate(chunks):
        parts.append(samples)
        parts.append(np.zeros(int((TRAIL if i == len(chunks) - 1 else PAUSE) * rate), dtype=np.float32))
    mix = np.concatenate(parts)
    sf.write(str(HERE / "voice.wav"), mix, rate, subtype="PCM_16")

    sentences = [
        {"text": text, "start": round(s, 3), "end": round(e, 3)}
        for (text, _, _), (s, e) in zip(chunks, plan)
    ]
    words = []
    for (text, _, _), (s, e) in zip(chunks, plan):
        words.extend(word_windows(text, s, e - s))

    (HERE / "sentences.json").write_text(json.dumps(sentences, indent=1))
    (HERE / "words.json").write_text(json.dumps(words, indent=1))

    total = plan[-1][1] + TRAIL
    print(f"voice: {len(lines)} sentences, total {total:.2f}s (rate {rate})")
    for i, row in enumerate(sentences, 1):
        print(f"  {i:2d}. [{row['start']:6.2f} .. {row['end']:6.2f}]  {row['text'][:70]}")


if __name__ == "__main__":
    main()
