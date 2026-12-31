"""The client's rules, against a simulated machine. What a test expects comes from the machine's
description or its machine file, not from the names of one machine."""

import time
from importlib.metadata import version

import pytest

from ethercat_machine import (INTERFACE_VERSION, MayNotCommand, NoAnswer, ObjectFailed, QueueFull, Rejected,
                              UnknownTarget, _plain, _value, axis, connect, pb)


@pytest.fixture()
def machine(address):
    with connect(address) as machine:
        yield machine


def targets(machine, kind, **wanted):
    """The machine's targets of a kind of the interface, with these fields as given."""
    return [target for target in machine.description.targets
            if target.kind == kind and all(getattr(target, field) == value for field, value in wanted.items())]


def highest(target) -> float | None:
    """The highest value the description allows the target."""
    limits = [limit.max for limit in target.limits
              if limit.quantity == pb.QUANTITY_VALUE and limit.HasField("max")]
    return limits[0] if limits else None


def speed_changes(stated) -> str:
    """An integer that clients write: how many speed changes the next move has. Without a move
    the machine sets it back to 0."""
    profile = next(name for name, keys in stated["function"].items() if keys["type"] == "move_profile")
    return f"{profile}.count"


def test_a_name_the_machine_lacks_fails_the_connect(address, machine):
    known = machine.description.targets[0].name
    misspelt = known + "-misspelt"
    with pytest.raises(UnknownTarget) as refused:
        connect(address, targets=[known, misspelt])
    assert refused.value.names == [misspelt]


def test_a_set_is_applied_and_read_back(machine):
    # A level no terminal backs: the machine holds what it was sent.
    held = targets(machine, pb.KIND_BOOLEAN, writable=True, virtual=True)[0].name
    for level in (True, False):
        applied_in = machine.set(held, level)
        reading = machine.read(held)[held]
        assert reading.value is level
        assert reading.period >= applied_in


def test_a_command_that_is_not_answered_in_time_is_told_as_one_nobody_knows_the_outcome_of(address):
    with connect(address) as machine:
        held = targets(machine, pb.KIND_BOOLEAN, writable=True, virtual=True)[0].name
        machine._timeout = 1e-6
        with pytest.raises(NoAnswer):
            machine.set(held, False)


def test_a_float_target_takes_an_int_and_a_float_alike_and_reads_as_a_float(machine):
    # Only a scale gives a number that a device takes its unit.
    written = next(target for target in targets(machine, pb.KIND_FLOAT, writable=True)
                   if (highest(target) or 0) >= 41 and target.HasField("unit") and not target.HasField("part_of"))
    for value in (40, 40.0, 40.5):
        machine.set(written.name, value)
        # As close as the device resolves it, which is far finer than this.
        read = machine.read(written.name)[written.name].value
        assert type(read) is float
        assert read == pytest.approx(value, abs=0.01)


def test_an_integer_target_takes_an_int_reads_as_one_and_rejects_a_float_and_a_bool(machine, stated):
    count = speed_changes(stated)
    machine.set(count, 1)
    for other in (1.0, 0.5, True):
        with pytest.raises(Rejected) as rejected:
            machine.set(count, other)
        assert rejected.value.reason == "wrong_value_kind", other
    assert type(machine.read(count)[count].value) is int


@pytest.mark.parametrize("number", [-2**63, -1, 0, 2**53 + 1, 2**63 - 1])
def test_an_integer_of_64_bits_is_sent_and_read_as_it_is(number):
    carried = pb.Value.FromString(_value(number, pb.KIND_INTEGER).SerializeToString())
    assert repr(_plain(carried)) == repr(number)


def test_an_integer_beyond_64_bits_is_an_error_and_nothing_of_its_call_is_sent(machine, stated):
    held = targets(machine, pb.KIND_BOOLEAN, writable=True, virtual=True)[0].name
    before = machine.read(held)[held].value
    for beyond in (2**63, -2**63 - 1):
        with pytest.raises(ValueError):
            machine.command([(held, not before), (speed_changes(stated), beyond)])
    assert machine.read(held)[held].value is before


def test_a_float_reads_as_a_float_also_without_decimals_and_an_absent_one_as_none():
    for number in (40.0, 40.5):
        assert repr(_plain(_value(number, pb.KIND_FLOAT))) == repr(number)
    assert _plain(pb.Value(float=pb.Float())) is None


def test_a_safety_blocks_state_reads_as_a_code_the_description_has_the_name_of(machine, stated):
    block = next(name for name, keys in stated["signal"].items() if "state" in keys)
    assert machine.read(block)[block].value in [code.code for code in machine.targets[block].codes]


def test_a_rejection_in_a_group_names_its_command(machine):
    setting = next(target for target in targets(machine, pb.KIND_FLOAT, writable=True) if highest(target))
    most = highest(setting)
    with pytest.raises(Rejected) as rejected:
        machine.command([(setting.name, most), (setting.name, most + 1), (setting.name, most)])
    assert (rejected.value.command, rejected.value.target) == (1, setting.name)
    assert rejected.value.reason == "out_of_range"
    assert rejected.value.queued and rejected.value.period > 0
    # The command before the rejected one stays applied.
    assert machine.read(setting.name)[setting.name].value == pytest.approx(most)


def test_a_rejection_shows_its_target_and_the_servers_sentence(machine):
    drive = targets(machine, pb.KIND_AXIS, virtual=False)[0].name
    with pytest.raises(Rejected) as rejected:
        machine.set(drive, axis("home"))
    assert rejected.value.rejection.explanation
    assert drive in str(rejected.value) and rejected.value.rejection.explanation in str(rejected.value)


def test_a_rejection_of_commands_that_were_not_queued_says_so(machine):
    held = targets(machine, pb.KIND_BOOLEAN, writable=True, virtual=True)[0].name
    before = machine.read(held)[held].value
    reading_only = pb.Value(axis=pb.AXIS_STATE_IDLE)
    with pytest.raises(Rejected) as rejected:
        machine.command([(held, not before), (held, reading_only)])
    assert not rejected.value.queued
    assert (rejected.value.command, rejected.value.reason) == (1, "wrong_value_kind")
    assert machine.read(held)[held].value is before


def test_more_commands_than_the_queue_holds_raise_queue_full_and_send_none(machine):
    held = targets(machine, pb.KIND_BOOLEAN, writable=True, virtual=True)[0].name
    before = machine.read(held)[held].value
    with pytest.raises(QueueFull):
        machine.command([(held, not before)] * 50_000)
    assert machine.read(held)[held].value is before


def test_a_followed_target_is_told_no_more_often_than_asked(machine):
    # The cycle's own measurements move in nearly every cycle.
    moving = [target.name for target in targets(machine, pb.KIND_FLOAT, writable=False, virtual=True)
              if target.HasField("unit") and not target.HasField("device")]
    period_ms = machine.description.period_us / 1000
    apart_ms = round(10 * period_ms)
    told: dict[str, list[int]] = {}
    until = time.monotonic() + 60 * period_ms / 1000
    with machine.follow(*moving, at_most_every_ms=apart_ms) as following:
        for reading in following:
            told.setdefault(reading.target, []).append(reading.period)
            if time.monotonic() > until:
                break
    assert max(len(periods) for periods in told.values()) >= 3
    for name, periods in told.items():
        apart = [later - earlier for earlier, later in zip(periods, periods[1:])]
        assert all(cycles * period_ms >= apart_ms for cycles in apart), (name, periods)


def test_a_refusal_carries_its_function_blocks_name(machine, stated):
    # A block that takes its outputs to a fallback while no client keeps its heartbeat going
    # refuses a command to one of them; nothing here keeps it going.
    block, keys = next((name, keys) for name, keys in stated["function"].items() if keys["type"] == "fallback")
    output, fallback = next((name, level) for name, level in keys["set"].items() if isinstance(level, bool))
    time.sleep(2 * keys["quiet_ms"] / 1000)
    with pytest.raises(Rejected) as rejected:
        machine.set(output, not fallback)
    assert rejected.value.function_block == block
    assert block in machine.description.function_blocks
    assert rejected.value.why
    assert block in str(rejected.value)


def test_a_client_of_an_incompatible_version_reads_and_may_not_command(address, machine):
    major, rest = INTERFACE_VERSION.split(".", 1)
    held = targets(machine, pb.KIND_BOOLEAN, writable=True, virtual=True)[0].name
    before = machine.read(held)[held].value
    with connect(address, interface_version=f"{int(major) + 1}.{rest}") as other:
        assert not other.may_command
        assert other.read(held)[held].value is before
        with pytest.raises(MayNotCommand):
            other.set(held, not before)
    assert machine.may_command
    assert machine.read(held)[held].value is before


def test_an_axis_reads_as_its_state_and_accepts_a_command_by_its_name(machine):
    drive = targets(machine, pb.KIND_AXIS, virtual=False)[0].name
    states = {name.removeprefix("AXIS_STATE_").lower() for name in pb.AxisState.keys()}
    assert machine.read(drive)[drive].value in states
    for command in ("stop", "move_to"):
        assert axis(command).WhichOneof("is") == command
    to = axis("move_to", position=7, direction="negative").move_to
    assert (to.position, to.direction) == (7, pb.DIRECTION_NEGATIVE)
    assert axis("speed", 5).speed == 5
    with pytest.raises(ValueError):
        axis("fly")


def test_an_object_of_a_device_is_read_on_a_server_started_for_debugging(machine):
    assert machine.description.object_access
    # The identity object's vendor, which the description states for every device.
    position, device = next((position, device) for position, device in enumerate(machine.description.devices))
    vendor = machine.read_object(position, 0x1018, 1)
    assert int.from_bytes(vendor, "little") == device.vendor


def test_an_object_the_device_lacks_raises_the_devices_abort_code(machine):
    drive = targets(machine, pb.KIND_AXIS, virtual=False)[0].device
    with pytest.raises(ObjectFailed) as failed:
        machine.read_object(drive, 0x1234, 0)
    assert failed.value.abort and failed.value.failure is None


def test_the_package_has_the_version_of_the_interface_it_was_built_from(machine):
    assert version("ethercat-machine-client") == INTERFACE_VERSION
    assert machine.description.interface_version == INTERFACE_VERSION
