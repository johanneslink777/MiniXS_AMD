import io
import unittest

from presentmon import analyze, summarize


HEADER = (
    "ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents,"
    "Dropped,msBetweenDisplayChange\n"
)


def capture(*lines, **options):
    return analyze(io.StringIO(HEADER + "\n".join(lines)), min_intervals=1, min_seconds=0, **options)


class PresentMonTests(unittest.TestCase):
    def test_presents_and_display_changes_have_separate_cadence(self):
        report = capture(
            "10,0xabc,1,0,0,0",
            "10,0xabc,1.010,10,1,0",
            "10,0xabc,1.030,20,0,30",
            "10,0xabc,1.040,10,0,10",
        )
        self.assertEqual(report["dropped_presents"], 1)
        self.assertEqual(report["present_timing"]["average_fps"], 75)
        self.assertEqual(report["present_timing"]["one_percent_low_fps"], 50)
        self.assertEqual(report["display_change_timing"]["average_fps"], 50)
        self.assertEqual(report["display_change_timing"]["frame_time_ms"]["p99"], 30)

    def test_select_process_and_chain_and_reject_ambiguity(self):
        lines = ("10,0xabc,1,0,0,0", "11,0xdef,1.01,0,0,0", "10,0xABC,1.02,20,0,20")
        with self.assertRaisesRegex(ValueError, "Multiple processes"):
            capture(*lines)
        self.assertEqual(capture(*lines, pid=10, swap_chain="0xabc")["present_rows"], 2)
        with self.assertRaisesRegex(ValueError, "No rows match"):
            capture(*lines, pid=12)

    def test_partial_display_metrics_stay_unavailable(self):
        report = capture("10,0xabc,1,0,0,0", "10,0xabc,1.01,10,0,10", "10,0xabc,1.02,10,0,NA")
        self.assertIsNone(report["display_change_timing"])
        self.assertEqual(report["unavailable_display_intervals"], 1)

    def test_all_dropped_capture_retains_present_timing(self):
        report = capture("10,0xabc,1,0,1,NA", "10,0xabc,1.01,10,1,NA")
        self.assertEqual(report["dropped_present_fraction"], 1)
        self.assertEqual(report["present_timing"]["average_fps"], 100)
        self.assertIsNone(report["display_change_timing"])

    def test_invalid_or_short_capture_is_rejected(self):
        for bad in ("nan", "inf", "0", "-1"):
            with self.subTest(bad=bad), self.assertRaisesRegex(ValueError, "MsBetweenPresents|positive"):
                capture("10,0xabc,1,0,0,0", f"10,0xabc,1.02,{bad},0,20")
        with self.assertRaisesRegex(ValueError, "timestamps must strictly increase"):
            capture("10,0xabc,1,0,0,0", "10,0xabc,1,10,0,10")
        with self.assertRaisesRegex(ValueError, "Required"):
            analyze(io.StringIO(HEADER + "10,0xabc,1,0,0,0\n10,0xabc,2,1000,0,1000\n"))
        with self.assertRaisesRegex(ValueError, "Missing"):
            analyze(io.StringIO("CPUStartTime,MsCPUBusy\n1,5\n"))

    def test_slowest_percent_uses_ceiling_and_percentile_uses_nearest_rank(self):
        report = summarize([10] * 100 + [50])
        self.assertAlmostEqual(report["one_percent_low_fps"], 1000 / 30)
        self.assertEqual(report["frame_time_ms"]["p99"], 10)
        self.assertEqual(report["frame_time_ms"]["p99.9"], 50)
        self.assertEqual(report["hitches"]["over_25_ms"], 1)


if __name__ == "__main__":
    unittest.main()
