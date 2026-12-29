from pathlib import Path
import re
import subprocess
import time

ROOT = Path(__file__).resolve().parent
TASKS = ROOT / "TASKS.md"
REVIEW = ROOT / "reviews" / "milestone-01.md"

PROMPT = """
You are the independent reviewer.

Read AGENTS.md, DESIGN.md, and TASKS.md.
Review Milestone 1 and the current implementation.
Inspect tracked and untracked source files.

Look for bugs, concurrency issues, incorrect behavior,
and missing tests.

Return a Markdown review with severity, file locations,
evidence, and suggested fixes.

Do not modify any files. Return the review as your answer.
"""


def ready_for_review():
    if not TASKS.exists():
        return False

    content = TASKS.read_text(encoding="utf-8")

    section = re.search(
        r"^##\s+Milestone\s+1\b[^\n]*"
        r"(.*?)(?=^##\s|\Z)",
        content,
        re.MULTILINE | re.DOTALL | re.IGNORECASE,
    )

    return bool(
        section and re.search(
            r"^\s*Status:\s*In Review\s*$",
            section.group(1),
            re.MULTILINE | re.IGNORECASE,
        )
    )


print("Watching for Milestone 1...")

try:
    while not ready_for_review():
        time.sleep(10)

    if REVIEW.exists():
        print("Review already exists. Stopping.")
    else:
        print("Milestone 1 ready. Starting Grok.")

        result = subprocess.run(
            ["grok", "--no-auto-update", "-p", PROMPT],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=True,
        )

        if not result.stdout.strip():
            raise RuntimeError("Grok returned an empty review.")

        REVIEW.parent.mkdir(parents=True, exist_ok=True)
        REVIEW.write_text(result.stdout, encoding="utf-8")
        print(f"Review saved to {REVIEW}")

except KeyboardInterrupt:
    print("Watcher stopped.")
except subprocess.CalledProcessError as error:
    print("Grok failed:", error.stderr or error.stdout)