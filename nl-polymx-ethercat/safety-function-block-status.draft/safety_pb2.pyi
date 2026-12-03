from google.protobuf.internal import containers as _containers
from google.protobuf.internal import enum_type_wrapper as _enum_type_wrapper
from google.protobuf import descriptor as _descriptor
from google.protobuf import message as _message
from collections.abc import Iterable as _Iterable, Mapping as _Mapping
from typing import ClassVar as _ClassVar, Optional as _Optional, Union as _Union

DESCRIPTOR: _descriptor.FileDescriptor

class State(int, metaclass=_enum_type_wrapper.EnumTypeWrapper):
    __slots__ = ()
    UNDEFINED: _ClassVar[State]
    RUN: _ClassVar[State]
    STOP: _ClassVar[State]
    SAFE: _ClassVar[State]
    ERROR: _ClassVar[State]
    RESET: _ClassVar[State]
    START: _ClassVar[State]
UNDEFINED: State
RUN: State
STOP: State
SAFE: State
ERROR: State
RESET: State
START: State

class Empty(_message.Message):
    __slots__ = ()
    def __init__(self) -> None: ...

class Block(_message.Message):
    __slots__ = ("name", "state", "diag")
    NAME_FIELD_NUMBER: _ClassVar[int]
    STATE_FIELD_NUMBER: _ClassVar[int]
    DIAG_FIELD_NUMBER: _ClassVar[int]
    name: str
    state: State
    diag: int
    def __init__(self, name: _Optional[str] = ..., state: _Optional[_Union[State, str]] = ..., diag: _Optional[int] = ...) -> None: ...

class Blocks(_message.Message):
    __slots__ = ("cycle", "acquired_mono_ms", "blocks")
    CYCLE_FIELD_NUMBER: _ClassVar[int]
    ACQUIRED_MONO_MS_FIELD_NUMBER: _ClassVar[int]
    BLOCKS_FIELD_NUMBER: _ClassVar[int]
    cycle: int
    acquired_mono_ms: int
    blocks: _containers.RepeatedCompositeFieldContainer[Block]
    def __init__(self, cycle: _Optional[int] = ..., acquired_mono_ms: _Optional[int] = ..., blocks: _Optional[_Iterable[_Union[Block, _Mapping]]] = ...) -> None: ...

class Stop(_message.Message):
    __slots__ = ("sequence", "at_edge", "signals")
    class SignalsEntry(_message.Message):
        __slots__ = ("key", "value")
        KEY_FIELD_NUMBER: _ClassVar[int]
        VALUE_FIELD_NUMBER: _ClassVar[int]
        key: str
        value: bool
        def __init__(self, key: _Optional[str] = ..., value: _Optional[bool] = ...) -> None: ...
    SEQUENCE_FIELD_NUMBER: _ClassVar[int]
    AT_EDGE_FIELD_NUMBER: _ClassVar[int]
    SIGNALS_FIELD_NUMBER: _ClassVar[int]
    sequence: int
    at_edge: Blocks
    signals: _containers.ScalarMap[str, bool]
    def __init__(self, sequence: _Optional[int] = ..., at_edge: _Optional[_Union[Blocks, _Mapping]] = ..., signals: _Optional[_Mapping[str, bool]] = ...) -> None: ...
