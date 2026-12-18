"""Use unittest's own loader and require one terminal result per case."""
import json
from pathlib import Path
import sys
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
