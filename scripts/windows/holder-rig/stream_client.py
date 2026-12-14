# Sends a claude-shaped streaming /v1/messages request to this pane's ANTHROPIC_BASE_URL and logs every chunk.
import json, os, sys, time, urllib.request
out, delay = sys.argv[1], float(sys.argv[2]) if len(sys.argv) > 2 else 0
time.sleep(delay)
base = os.environ["ANTHROPIC_BASE_URL"]
body = json.dumps({"model": "claude-haiku-4-5", "max_tokens": 64, "stream": True, "messages": [{"role": "user", "content": "hi"}], "tools": [{"name": "t", "input_schema": {"type": "object"}}]}).encode()
req = urllib.request.Request(base.rstrip("/") + "/v1/messages", data=body, method="POST", headers={"content-type": "application/json", "authorization": "Bearer fake-rig-token", "anthropic-version": "2023-06-01"})
t0 = time.time()
with open(out, "a") as f:
    f.write("start %.1f %s\n" % (t0, base)); f.flush()
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            first = None; n = 0
            for line in r:
                if line.startswith(b"data:"):
                    n += 1
                    if first is None:
                        first = time.time() - t0
                        f.write("first %.1f\n" % first)
                    f.write("chunk %d %.1f\n" % (n, time.time() - t0)); f.flush()
            f.write("done %d %.1f\n" % (n, time.time() - t0))
    except Exception as e:
        f.write("error %r %.1f\n" % (e, time.time() - t0))
