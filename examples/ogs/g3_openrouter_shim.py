"""OpenAI-compatible shim over the OpenRouter connector's chat.py.

LightRAG (and similar tools) speak the OpenAI chat-completions
shape and expect a base URL plus a key. This workspace's
OpenRouter access runs through the connector surrogate in
bin/chat.py, which takes one system and one user string per call.
This shim listens on 127.0.0.1, translates each chat-completions
request into one chat.py invocation (system messages joined as
the system text, the remaining messages rendered with role
labels as the user text), and returns an OpenAI-shaped response.
No credential touches this process: chat.py attaches the stored
credential itself, and the shim ignores the caller's API key.

Usage: python3 openrouter_shim.py [port] [model]
"""

from __future__ import annotations

import json
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any

CHAT = "/home/hatch/workspace/custom-connectors/custom.legacy-openrouter/bin/chat.py"
ENV_PATH = "/opt/muse/skills/custom-connector-setup/bin"
MODEL = sys.argv[2] if len(sys.argv) > 2 else "openai/gpt-4o-mini"
SEM = threading.Semaphore(2)


def complete(messages: list[dict[str, Any]]) -> str:
    system = "\n\n".join(m["content"] for m in messages if m["role"] == "system")
    user = "\n\n".join(
        m["content"] if m["role"] == "user" else f"{m['role']}: {m['content']}"
        for m in messages
        if m["role"] != "system"
    )
    cmd = ["python3", CHAT, "--model", MODEL, "--user", user, "--max-tokens", "4096", "--timeout", "240"]
    if system:
        cmd += ["--system", system]
    import os

    env = dict(os.environ, PYTHONPATH=ENV_PATH)
    with SEM:
        out = subprocess.run(cmd, capture_output=True, text=True, env=env, timeout=300)
    if out.returncode != 0:
        raise RuntimeError(f"chat.py failed: {out.stderr[-400:]}")
    return out.stdout.strip()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
        pass

    def do_POST(self) -> None:
        if not self.path.rstrip("/").endswith("/chat/completions"):
            self.send_error(404)
            return
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        try:
            text = complete(body.get("messages", []))
            payload = {
                "id": "shim-1",
                "object": "chat.completion",
                "model": MODEL,
                "choices": [
                    {"index": 0, "message": {"role": "assistant", "content": text}, "finish_reason": "stop"}
                ],
                "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0},
            }
            data = json.dumps(payload).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except Exception as e:  # surface as a 500 the client can log
            data = json.dumps({"error": {"message": str(e)}}).encode()
            self.send_response(500)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 8932
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
