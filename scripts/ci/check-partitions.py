"""Compare the macOS JUnit results to both Cargo and nextest discovery."""
from collections import Counter
import json
from pathlib import Path
import sys
from xml.etree import ElementTree


def compare(label, expected, actual):
    if not expected or expected != actual:
        raise SystemExit(
            f"{label} mismatch. Missing: {expected - actual}. Extra: {actual - expected}."
        )


def check(folder):
    cargo = Counter(
        line.removesuffix(": test")
        for line in (folder / "cargo.txt").read_text().splitlines()
        if line.endswith(": test")
    )
    suites = json.loads((folder / "inventory.json").read_text())["rust-suites"]
    cases = {
        (suite["binary-id"], name): case["ignored"]
        for suite in suites.values()
        for name, case in suite["testcases"].items()
    }
    compare("Cargo vs nextest", cargo, Counter(name for _, name in cases))
    expected = Counter(key for key, ignored in cases.items() if not ignored)
    actual = Counter()
    for index in range(1, 4):
        report = ElementTree.parse(folder / f"shard-{index}.xml")
        for suite in report.iter("testsuite"):
            for case in suite.findall("testcase"):
                if any(case.find(tag) is not None for tag in ("error", "failure", "skipped")):
                    raise SystemExit(f"Unsuccessful test: {case.attrib['name']}")
                actual[suite.attrib["name"], case.attrib["name"]] += 1
    compare("Executed tests", expected, actual)
    print(f"Verified {len(expected)} tests exactly once, {sum(cases.values())} ignored.")


if __name__ == "__main__":
    check(Path(sys.argv[1]))
