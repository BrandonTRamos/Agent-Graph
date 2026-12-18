"""Use unittest's own loader and require one terminal result per case."""
import json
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


loader = unittest.TestLoader()
suite = loader.discover("scripts")
if loader.errors or not __debug__:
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
