"""Stage 1's done test: an agent builds a part from a document over MCP
in under a second and exports STEP.

Usage: python done_test.py MOGAMBO DOCUMENT.mogprt OUT_DIR

Starts `MOGAMBO mcp`, sends the MCP handshake and one `build_document`
call exporting `part.step`, as an agent would, and times the whole
session, starting the process included. Fails if it takes a second or
more, if the build fails or if an expectation is not met. Writes the
build report to OUT_DIR/part.json for check_step.py.
"""

import json
import pathlib
import subprocess
import sys
import time


def main(exe, document, out):
    out = pathlib.Path(out)
    out.mkdir(parents=True, exist_ok=True)
    source = pathlib.Path(document).read_text()
    messages = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize",
         "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": {"name": "done-test", "version": "0"}}},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/call",
         "params": {"name": "build_document",
                    "arguments": {"source": source, "export": ["part.step"]}}},
    ]
    start = time.perf_counter()
    done = subprocess.run(
        [exe, "mcp", "--files", str(out)],
        input="\n".join(json.dumps(m) for m in messages) + "\n",
        capture_output=True,
        text=True,
    )
    seconds = time.perf_counter() - start
    replies = [json.loads(line) for line in done.stdout.splitlines() if line.strip()]
    result = replies[-1].get("result", {})
    text = result.get("content", [{}])[0].get("text", "")
    if done.returncode != 0 or result.get("isError"):
        sys.exit(f"the build failed:\n{done.stderr}{text}")
    # The reply is the build report, then the files written.
    report = json.JSONDecoder().raw_decode(text)[0]
    if not report.get("ok"):
        sys.exit(f"an expectation was not met:\n{json.dumps(report['expectations'], indent=2)}")
    (out / "part.json").write_text(json.dumps(report))
    print(f"built and exported in {seconds * 1000:.0f} ms")
    if seconds >= 1.0:
        sys.exit("the done test allows under a second")
    if not (out / "part.step").exists():
        sys.exit("no STEP file was written")


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(*sys.argv[1:])
