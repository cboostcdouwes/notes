"""A simulated machine for the tests: the PolyMX machine's server on its simulated ring, started
on a free local port and stopped again.

The server is a Rust program of this repository. It is looked for in the cargo target folder, or
where `POLYMX_SERVER` says; build it with `cargo build -p polymx-machine --features simulated-ring`.
"""

import os
import signal
import socket
import subprocess
import tomllib
from pathlib import Path

import grpc
import pytest

REPOSITORY = Path(__file__).resolve().parents[2]
MACHINE_FILE = REPOSITORY / "crates" / "polymx-machine" / "machine.toml"


def server_program() -> Path:
    """The built server of the machine."""
    target = Path(os.environ.get("CARGO_TARGET_DIR", REPOSITORY / "target"))
    path = Path(os.environ.get("POLYMX_SERVER", target / "debug" / "polymx-server"))
    if not path.is_file():
        pytest.fail(f"the server is not built at {path}; build it or set POLYMX_SERVER", pytrace=False)
    return path


@pytest.fixture(scope="session")
def stated() -> dict:
    """What the machine file states."""
    return tomllib.loads(MACHINE_FILE.read_text())


@pytest.fixture(scope="session")
def address():
    """The address of a running simulated machine, started for debugging."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        address = f"127.0.0.1:{probe.getsockname()[1]}"
    server = subprocess.Popen(
        [server_program(), MACHINE_FILE, "--sim", "--address", address, "--debug-objects"],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    try:
        with grpc.insecure_channel(address) as channel:
            grpc.channel_ready_future(channel).result(timeout=20)
        yield address
    except grpc.FutureTimeoutError:
        server.kill()
        pytest.fail(f"the server did not come up: {server.stderr.read()}", pytrace=False)
    finally:
        server.send_signal(signal.SIGTERM)
        server.wait(timeout=20)
