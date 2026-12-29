"""A simulated machine for the tests: the PolyMX machine's server on its simulated ring, started
on a free local port and stopped again.

The server and the tool that writes its machine file are Rust programs of this repository. They
are looked for in the cargo target folder, or where `POLYMX_SERVER` and `POLYMX_TRANSLATE` say;
build them with `cargo build -p polymx-machine --features simulated-ring`.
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
CONFIG_OF_0_0_5 = REPOSITORY / "crates" / "polymx-machine" / "config-0.0.5"


def program(name: str, variable: str) -> Path:
    """A built Rust program of this repository."""
    target = Path(os.environ.get("CARGO_TARGET_DIR", REPOSITORY / "target"))
    path = Path(os.environ.get(variable, target / "debug" / name))
    if not path.is_file():
        pytest.fail(f"{name} is not built at {path}; build it or set {variable}", pytrace=False)
    return path


@pytest.fixture(scope="session")
def machine_file(tmp_path_factory) -> Path:
    """The PolyMX machine's file, written from the 0.0.5 configuration kept in the repository."""
    translate = program("polymx-translate", "POLYMX_TRANSLATE")
    written = subprocess.run([translate, CONFIG_OF_0_0_5], capture_output=True, text=True, check=True)
    path = tmp_path_factory.mktemp("machine") / "machine.toml"
    path.write_text(written.stdout)
    return path


@pytest.fixture(scope="session")
def stated(machine_file) -> dict:
    """What the machine file states."""
    return tomllib.loads(machine_file.read_text())


@pytest.fixture(scope="session")
def address(machine_file):
    """The address of a running simulated machine, started for debugging."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        address = f"127.0.0.1:{probe.getsockname()[1]}"
    server = subprocess.Popen(
        [program("polymx-server", "POLYMX_SERVER"), machine_file, "--sim", "--address", address, "--debug-objects"],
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
