"""A client of a machine on the generic EtherCAT server's gRPC interface.

The same for every machine: what a machine has is in its description, and a target is its name.
The interface itself, with what every call and value means, is `machine.proto`, from which
`machine_pb2` is generated; this module adds the connection, plain Python values, and errors
that keep what the server said.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from importlib import resources
from typing import Iterable, Iterator

import grpc
from google.protobuf import message_factory

from . import machine_pb2 as pb
from .machine_pb2_grpc import MachineStub

__all__ = [
    "INTERFACE_VERSION", "Following", "Machine", "MachineError", "MayNotCommand", "NoDebugAccess",
    "ObjectFailed", "QueueFull", "Reading", "Rejected", "UnknownTarget", "axis", "connect",
    "pb",
]

#: The version of the interface this package was built from.
INTERFACE_VERSION = (resources.files(__package__) / "INTERFACE_VERSION").read_text().strip()

# The metadata key a client states its version of the interface under, as `machine.proto` says
# in the comment on its service.
_VERSION_KEY = "x-api-semver"


class MachineError(Exception):
    """What a machine's server answered a call with, where that is no result."""


class UnknownTarget(MachineError):
    """The machine has no target of these names."""

    def __init__(self, names: list[str]):
        super().__init__(f"the machine has no target named {', '.join(names)}")
        self.names = names


class MayNotCommand(MachineError):
    """The server accepts no command from a client of this version of the interface."""


class QueueFull(MachineError):
    """The machine's command queue had no room in time. Nothing was sent to the machine."""


class NoAnswer(MachineError):
    """The server did not answer a command in time, or the connection broke. The machine may have
    carried it out."""


class NoDebugAccess(MachineError):
    """The server was not started for debugging: it gives no access to objects and registers."""


class ObjectFailed(MachineError):
    """A device's object or register was not read or written."""

    def __init__(self, abort: int | None, failure: str | None):
        super().__init__(failure if abort is None else f"the device aborted with {abort:#010x}")
        #: The device's SDO abort code, where it gave one.
        self.abort = abort
        self.failure = failure


class Rejected(MachineError):
    """A command was rejected. The commands of the call before it stay applied."""

    def __init__(self, rejection: pb.Rejection, command: int | None, target: str | None,
                 queued: bool, period: int):
        #: What the server said, as the interface has it, with its sentence for a person in
        #: `explanation`.
        self.rejection = rejection
        #: The place in the call, from 0, of the command the rejection is for, and its target.
        self.command = command
        self.target = target
        #: False where nothing of the call reached the machine; `period` is 0 then.
        self.queued = queued
        self.period = period
        why = rejection.WhichOneof("why")
        #: A function block refused it: its name and its reason.
        self.function_block = rejection.refused.function_block if why == "refused" else None
        self.why = rejection.refused.why if why == "refused" else None
        #: A reason of the interface's `Reason`, or of its `AxisRefusal`, as its word.
        self.reason = _word(pb.Reason, rejection.reason) if why == "reason" else None
        self.axis = _word(pb.AxisRefusal, rejection.axis) if why == "axis" else None
        #: What keeps commands from the devices now, as the word of the interface's `NotReached`.
        self.not_reached = _word(pb.NotReached, rejection.not_reached) if why == "not_reached" else None
        #: A reason of the target's device alone.
        self.device = rejection.device if why == "device" else None
        super().__init__(f"the command to {target} was rejected: {rejection.explanation}")


@dataclass(frozen=True)
class Reading:
    target: str
    #: A level is a bool, an integer an int, a float a float, or None while a sensor has no
    #: measurement, an axis its state as a word.
    value: object
    #: The cycle of the last valid exchange that carried the value. None: it never was read,
    #: and the value must not be shown as a reading.
    fresh_at: int | None
    #: The cycle the reading is of.
    period: int


def _prefix(enum) -> str:
    """What every name of one of the interface's enums starts with: `AxisState` has
    `AXIS_STATE_`."""
    return re.sub(r"(?<!^)(?=[A-Z])", "_", enum.DESCRIPTOR.name).upper() + "_"


def _word(enum, number: int) -> str | int:
    """A value of one of the interface's enums as its word, such as "idle"; the number itself
    where the enum has no name for it."""
    try:
        return enum.Name(number).removeprefix(_prefix(enum)).lower()
    except ValueError:
        return number


def _number(enum, word: str) -> int:
    return enum.Value(_prefix(enum) + word.upper())


def _plain(value: pb.Value) -> object:
    which = value.WhichOneof("is")
    if which is None:
        return None
    held = getattr(value, which)
    if which == "float":
        return held.value if held.HasField("value") else None
    if which == "axis":
        return _word(pb.AxisState, held)
    return held


def _value(value: object, kind: int) -> pb.Value:
    """What a program sends a target of this kind, as the interface carries it. An int is a float
    to a target of floats; anything else goes as what it is, for the server to refuse where that
    is not the target's kind."""
    if isinstance(value, pb.Value):
        return value
    if isinstance(value, pb.AxisCommand):
        return pb.Value(axis_command=value)
    if isinstance(value, bool):
        return pb.Value(boolean=value)
    if isinstance(value, float) or (isinstance(value, int) and kind == pb.KIND_FLOAT):
        return pb.Value(float=pb.Float(value=value))
    if isinstance(value, int):
        # Raises a ValueError for an integer that 64 bits do not hold.
        return pb.Value(integer=value)
    raise TypeError(f"{value!r} is no level, number or axis command")


def axis(command: str, *value: int, **fields: object) -> pb.AxisCommand:
    """A command to an axis, by its name in the interface's `AxisCommand`: `axis("home")`,
    `axis("move_to", position=600_000, direction="positive")`, `axis("speed", 500)`."""
    field = pb.AxisCommand.DESCRIPTOR.fields_by_name.get(command)
    if field is None:
        raise ValueError(f"the interface has no axis command named {command}")
    if field.message_type is None:
        return pb.AxisCommand(**{command: value[0]})
    message = message_factory.GetMessageClass(field.message_type)
    for name, value in fields.items():
        described = message.DESCRIPTOR.fields_by_name.get(name)
        if described is not None and described.enum_type is not None and isinstance(value, str):
            fields[name] = _number(getattr(pb, described.enum_type.name), value)
    return pb.AxisCommand(**{command: message(**fields)})


class Following(Iterator[Reading]):
    """The readings of followed targets as they come, until closed. Closing ends the call."""

    def __init__(self, call):
        self._call = call

    def __next__(self) -> Reading:
        try:
            told = next(self._call)
        except grpc.RpcError as error:
            if error.code() == grpc.StatusCode.CANCELLED:
                raise StopIteration from None
            raise
        return _reading(told)

    def close(self) -> None:
        self._call.cancel()

    def __enter__(self) -> "Following":
        return self

    def __exit__(self, *_) -> None:
        self.close()


def _reading(told: pb.Told) -> Reading:
    fresh_at = told.reading.fresh_at if told.reading.HasField("fresh_at") else None
    return Reading(told.target, _plain(told.reading.value), fresh_at, told.period)


class Machine:
    """A connection to one machine's server. Made by `connect`."""

    def __init__(self, channel: grpc.Channel, interface_version: str, timeout: float):
        self._channel = channel
        self._stub = MachineStub(channel)
        self._metadata = ((_VERSION_KEY, interface_version),)
        self._timeout = timeout
        #: What the machine is, as the interface's `Description`.
        self.description: pb.Description = self._call(self._stub.Describe, pb.DescribeRequest())
        #: The machine's targets as the description has them, by name.
        self.targets: dict[str, pb.Target] = {target.name: target for target in self.description.targets}
        #: Whether the server accepts commands from this client's version of the interface.
        self.may_command: bool = self._call(self._stub.Hello, pb.HelloRequest()).may_command

    def _call(self, method, request):
        return method(request, metadata=self._metadata, timeout=self._timeout)

    def check(self, names: Iterable[str]) -> None:
        """Raises `UnknownTarget` for the names the machine has no target of."""
        unknown = [name for name in names if name not in self.targets]
        if unknown:
            raise UnknownTarget(unknown)

    def read(self, *names: str) -> dict[str, Reading]:
        """The readings of these targets in the latest cycle, by name."""
        self.check(names)
        told = self._call(self._stub.Read, pb.TargetNames(targets=names)).readings
        return {reading.target: _reading(reading) for reading in told}

    def set(self, name: str, value: object) -> int:
        """Sends one target a level (bool), a number (int or float) or an axis command (`axis`). Returns
        the cycle that applied it; raises `Rejected` where it was not applied."""
        return self.command([(name, value)])

    def command(self, commands: Iterable[tuple[str, object]]) -> int:
        """Sends several commands as one group: one cycle carries them out in this order and stops at
        the first it rejects. Returns the cycle that applied them all; raises `Rejected`, which
        says which command it is for, and `NoAnswer` where nobody knows what came of them."""
        commands = list(commands)
        self.check(name for name, _ in commands)
        sent = [pb.TargetValue(target=name, value=_value(value, self.targets[name].kind))
                for name, value in commands]
        try:
            outcome = self._call(self._stub.Command, pb.Commands(commands=sent))
        except grpc.RpcError as error:
            if error.code() == grpc.StatusCode.FAILED_PRECONDITION:
                raise MayNotCommand(error.details()) from None
            if error.code() in (grpc.StatusCode.DEADLINE_EXCEEDED, grpc.StatusCode.UNAVAILABLE):
                raise NoAnswer(error.details()) from None
            raise
        if not outcome.HasField("rejection"):
            return outcome.period
        rejection = outcome.rejection
        if rejection.reason == pb.REASON_QUEUE_FULL:
            raise QueueFull(rejection.explanation)
        place = rejection.command if rejection.HasField("command") else None
        target = commands[place][0] if place is not None else None
        raise Rejected(rejection, place, target, outcome.HasField("period"), outcome.period)

    def follow(self, *names: str, at_most_every_ms: int = 0) -> Following:
        """The readings of these targets: at once, then whenever one differs from what was told
        last. With `at_most_every_ms` 0 no change is missed, also one that lasts a single cycle.
        With a time, two readings of a target are at least that far apart, and what happened in
        between is not told: a change that came and went is missed."""
        self.check(names)
        asked = pb.FollowRequest(targets=names, at_most_every_ms=at_most_every_ms)
        return Following(self._stub.Follow(asked, metadata=self._metadata))

    def _debug(self) -> None:
        if not self.description.object_access:
            raise NoDebugAccess("the server was not started for debugging")

    @staticmethod
    def _read(reply) -> bytes:
        which = reply.WhichOneof("is")
        if which in (None, "data"):
            return reply.data
        raise ObjectFailed(reply.abort if which == "abort" else None,
                           reply.failure if which == "failure" else None)

    def read_object(self, device: int, index: int, subindex: int) -> bytes:
        """An object of the dictionary of the device at this ring position."""
        self._debug()
        asked = pb.ObjectRequest(device=device, index=index, subindex=subindex)
        return self._read(self._call(self._stub.ReadObject, asked))

    def write_object(self, device: int, index: int, subindex: int, data: bytes) -> None:
        self._debug()
        asked = pb.ObjectWrite(device=device, index=index, subindex=subindex, data=data)
        self._read(self._call(self._stub.WriteObject, asked))

    def read_register(self, device: int, address: int, length: int) -> bytes:
        """Registers of the EtherCAT controller of the device at this ring position."""
        self._debug()
        asked = pb.RegisterRequest(device=device, address=address, bytes=length)
        return self._read(self._call(self._stub.ReadRegister, asked))

    def write_register(self, device: int, address: int, data: bytes) -> None:
        self._debug()
        asked = pb.RegisterWrite(device=device, address=address, data=data)
        self._read(self._call(self._stub.WriteRegister, asked))

    def close(self) -> None:
        self._channel.close()

    def __enter__(self) -> "Machine":
        return self

    def __exit__(self, *_) -> None:
        self.close()


def connect(address: str, targets: Iterable[str] = (), *,
            interface_version: str = INTERFACE_VERSION, timeout: float = 5.0) -> Machine:
    """Connects to the machine's server at `host:port` and reads its description.

    `targets` are the names the program is going to use: one the machine does not have raises
    `UnknownTarget` here, before anything is done with the machine. `timeout` is for every call
    but a follow, in seconds.
    """
    channel = grpc.insecure_channel(address)
    try:
        machine = Machine(channel, interface_version, timeout)
        machine.check(targets)
    except BaseException:
        channel.close()
        raise
    return machine
