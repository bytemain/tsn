#!/usr/bin/env python3
"""Linux package smoke test. Run with Node 24, OpenSSL and TSN=/path/to/tsn."""
import os
from pathlib import Path
import signal
import socket
import ssl
import subprocess as sp
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "tests/sigpipe.ts"


def check(kind, status, output):
    codes = ["EPIPE"] if kind in ("pipe", "unix") else ["EPIPE", "ECONNRESET"]
    if status or output not in [f"{kind} {code} alive\n" for code in codes]:
        raise RuntimeError(f"{kind} exited with {status}, output {output!r}")
    print(output.strip(), flush=True)


def closed_fd(cmd, kind):
    if kind == "pipe":
        reader, fd = os.pipe()
        os.close(reader)
    else:
        reader, writer = socket.socketpair()
        reader.close()
        fd = writer.detach()
    try:
        # restore_signals resets Python's own SIG_IGN on exec.
        p = sp.run([*cmd, kind, str(fd)], pass_fds=(fd,), restore_signals=True,
                   stdout=sp.PIPE, text=True, timeout=10)
        check(kind, p.returncode, p.stdout)
    finally:
        os.close(fd)


def loopback(cmd, ctx):
    kind = "tls" if ctx else "tcp"
    with socket.socket() as server:
        server.settimeout(10)
        server.bind(("127.0.0.1", 0))
        server.listen(1)
        argv = [*cmd, kind, str(server.getsockname()[1])]
        with sp.Popen(argv, stdin=sp.PIPE, stdout=sp.PIPE, text=True, restore_signals=True) as p:
            try:
                conn, _ = server.accept()
                with conn:
                    conn.settimeout(10)
                    with ctx.wrap_socket(conn, server_side=True) if ctx else conn as peer:
                        if peer.recv(1) != b"x":
                            raise RuntimeError("no data before peer close")
                output, _ = p.communicate("!", timeout=10)
                check(kind, p.returncode, output)
            finally:
                if p.poll() is None:
                    p.kill()


def run(work):
    signal.pthread_sigmask(signal.SIG_UNBLOCK, {signal.SIGPIPE})
    if sp.run(["/bin/sh", "-c", "kill -PIPE $$"]).returncode != -signal.SIGPIPE:
        raise RuntimeError("test process inherited a protected SIGPIPE")
    cert, key = work / "cert.pem", work / "key.pem"
    sp.run(["openssl", "req", "-x509", "-nodes", "-newkey", "rsa:2048", "-days", "1",
            "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost",
            "-addext", "basicConstraints=critical,CA:FALSE", "-keyout", key, "-out", cert],
           check=True, stderr=sp.PIPE)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(cert, key)
    os.environ["NODE_EXTRA_CA_CERTS"] = str(cert)
    exe = work / "client"
    tsn = os.environ.get("TSN", ROOT / "target/release/tsn")
    sp.run([tsn, "build", "--release", "--no-cache", SOURCE, "-o", exe], check=True)
    for name, cmd in [("node", ["node", SOURCE]), ("tsn", [exe])]:
        print(name, flush=True)
        for kind in ("pipe", "unix"):
            closed_fd(cmd, kind)
        loopback(cmd, None)
        loopback(cmd, ctx)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp))
