"""Use unittest's own loader and require one terminal result per case."""
import json
from pathlib import Path
import subprocess
import sys
import traceback
import unittest


def cases(suite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from cases(item)
        else:
            yield item.id()


class Results(unittest.TestResult):
    def addSuccess(self, test):
        rows.append((test.id(), "passed"))

    def addFailure(self, test, err):
        self.addError(test, err)

    def addError(self, test, err):
        # Only an exception inside the test can establish a product failure. A
        # fixture, missing dependency or failed child process is inconclusive.
        _, error, trace = err
        method = getattr(test, getattr(test, "_testMethodName", ""), None)
        code = getattr(method, "__code__", None)
        if (isinstance(error, (OSError, ImportError, MemoryError, subprocess.SubprocessError))
                or not isinstance(error, Exception)
                or not any(frame.f_code is code for frame, _ in traceback.walk_tb(trace))):
            return super().addError(test, err)
        rows.append((test.id(), "failed"))

    def addSkip(self, test, reason):
        rows.append((test.id(), "skipped"))


suite = unittest.TestSuite()
for directory, pattern in [
    ("scripts", "test*.py"),
    ("service/tests", "test*.py"),
    ("service/tests", "workspace_artifacts.py"),
]:
    if Path(directory).is_dir():
        loader = unittest.TestLoader()
        suite.addTests(loader.discover(directory, pattern=pattern))
        if loader.errors:
            sys.exit(78)
if not __debug__:
    sys.exit(78)
if sys.argv[1] == "list":
    print(json.dumps(list(cases(suite))))
else:
    rows = []
    result = Results()
    suite.run(result)
    if result.errors or result.expectedFailures or result.unexpectedSuccesses:
        sys.exit(78)
    print(json.dumps(rows))
    sys.exit(int(any(status == "failed" for _, status in rows)))
