#!/usr/bin/env python3
"""A stand-in for the assistant's service, for the application's self-test.

Serves HTTPS on this machine only, and answers 200 to a request that looks
as the application's requests must: a POST to /v1/messages carrying the
self-test's key (which is no secret) and the service's headers, with a JSON
body. Anything else is answered 400 with the reason, which the self-test
prints.

    python3 tools/assistant_test_server.py --cert cert.pem --key key.pem --port 47443
"""

import argparse
import json
import ssl
from http.server import BaseHTTPRequestHandler, HTTPServer

# The key the application's self-test keeps and sends: not a secret.
TEST_KEY = "mogambo-self-test-key-not-a-secret"


def fault(handler, body):
    """Why a request is not what the application must send, or None."""
    if handler.path != "/v1/messages":
        return f"the path is {handler.path}"
    if handler.headers.get("x-api-key") != TEST_KEY:
        return "the key header is missing or is not the test key"
    if not handler.headers.get("anthropic-version"):
        return "the version header is missing"
    if handler.headers.get("content-type") != "application/json":
        return f"the content type is {handler.headers.get('content-type')}"
    try:
        json.loads(body)
    except ValueError:
        return "the body is not JSON"
    return None


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        length = int(self.headers.get("content-length") or 0)
        body = self.rfile.read(length)
        why = fault(self, body)
        reply = json.dumps({"ok": True} if why is None else {"error": why}).encode()
        self.send_response(200 if why is None else 400)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(reply)))
        self.end_headers()
        self.wfile.write(reply)
        print("accepted" if why is None else f"refused: {why}", flush=True)

    def log_message(self, *_):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--cert", required=True)
    parser.add_argument("--key", required=True)
    parser.add_argument("--port", type=int, required=True)
    args = parser.parse_args()
    server = HTTPServer(("127.0.0.1", args.port), Handler)
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(args.cert, args.key)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    print(f"listening on https://127.0.0.1:{args.port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
