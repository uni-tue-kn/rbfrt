"""Inject one distinctive test frame and check the egress veth."""
import os
import socket
import sys
import time

kind, value, expected = map(int, sys.argv[1:])
frame = (bytes.fromhex("020000000002020000000001") +
         kind.to_bytes(2, "big") + value.to_bytes(4, "big") + os.urandom(64))

with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3)) as rx, \
     socket.socket(socket.AF_PACKET, socket.SOCK_RAW) as tx:
    rx.bind(("q" + os.environ["OUT_PORT"], 0))
    tx.bind(("q" + os.environ["IN_PORT"], 0))
    tx.send(frame)
    deadline = time.monotonic() + (5 if expected else 1)
    received = False
    while time.monotonic() < deadline:
        rx.settimeout(max(0.001, deadline - time.monotonic()))
        try:
            if rx.recv(2048).startswith(frame):
                received = True
                break
        except socket.timeout:
            break
    if received != bool(expected):
        sys.exit(f"frame kind={kind:#x}, value={value:#x}, received={received}")
