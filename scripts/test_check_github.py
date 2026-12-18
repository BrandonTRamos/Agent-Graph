"""Failure modes Cargo's process exit alone cannot distinguish."""
from pathlib import Path
import runpy
import unittest

check = runpy.run_path(str(Path(__file__).with_name("check-github")))
report = check["report"]
names = check["TESTS"]
green = "".join(f"test {name} ... ok\n" for name in names)
summary = f"test result: ok. {len(names)} passed; 0 failed; 0 ignored;"


class Evidence(unittest.TestCase):
    def test_requires_every_result_and_completion(self):
        self.assertEqual(report(green + summary, 0)[0], 0)
        for output in [
            "test result: ok. 0 passed; 0 failed; 0 ignored;",
            green,
            green.replace(names[0], names[1]) + summary,
            green.replace("... ok", "... ignored", 1) + summary,
            green.replace("... ok", "... FAILED", 1) + summary,
            green.split("\n", 1)[1] + summary,
        ]:
            with self.subTest(output=output):
                self.assertNotEqual(report(output, 0)[0], 0)

    def test_interrupted_or_failed_cargo_wins_even_after_green_output(self):
        for status in [101, 130, 143]:
            self.assertEqual(report(green + summary, status)[0], status)

    def test_multiple_failures_preserve_order_and_only_safe_values(self):
        output = green.replace("... ok", "... FAILED", 2)
        for i, name in enumerate(names[:2]):
            output += f"""
---- {name} stdout ----

thread panicked at service/tests/github.rs:{i + 1}:9:
synthetic-private-value
  left: String("passed")
 right: "failed"

"""
        status, lines = report(output, 101)
        self.assertEqual(status, 101)
        self.assertNotIn("synthetic-private-value", "\n".join(lines))
        for i, name in enumerate(names[:2]):
            self.assertEqual(
                lines[i + 1],
                f"FAILED {name} at service/tests/github.rs:{i + 1}:9 expected failed, actual passed",
            )


if __name__ == "__main__":
    unittest.main()
