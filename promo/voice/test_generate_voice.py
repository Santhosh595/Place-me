"""Unit tests for the timing math in generate_voice.py (no Kokoro needed).

Run: /tmp/hf-tts-venv/bin/python -m pytest promo/voice/test_generate_voice.py -q
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from generate_voice import build_mix_plan, word_windows


def test_build_mix_plan_windows_are_contiguous_with_pauses():
    durations = [2.0, 3.0]
    plan = build_mix_plan(durations, lead=0.5, pause=0.25, trail=0.5)
    # sentence 1: [0.5, 2.5), pause, sentence 2: [2.75, 5.75), trail to 6.25
    assert plan == [(0.5, 2.5), (2.75, 5.75)]
    total = plan[-1][1] + 0.5
    assert total == 6.25


def test_word_windows_cover_sentence_by_character_offset():
    words = word_windows("A fee demand adds forty-five points.", 10.0, 2.0)
    assert words[0]["word"] == "A"
    assert words[0]["start"] == 10.0
    # last word ends at sentence end
    assert abs(words[-1]["end"] - 12.0) < 1e-9
    # monotonic, non-overlapping
    for a, b in zip(words, words[1:]):
        assert a["end"] <= b["start"] + 1e-9
    starts = {w["word"]: w["start"] for w in words}
    assert starts["forty-five"] > starts["adds"]


def test_word_windows_handle_empty_text():
    assert word_windows("", 0.0, 1.0) == []
    assert word_windows("   ", 0.0, 1.0) == []
