"""Built-in stand-in for `typing_extensions`: its labels, taken from `typing`."""
from typing import Any, ClassVar, Final, Literal, NamedTuple, NoReturn, Optional, ParamSpec, Protocol, Self, TypeAlias, TypedDict, TypeGuard, TypeVar, TypeVarTuple, Union, Unpack, TYPE_CHECKING, cast, final, overload, runtime_checkable


def override(arg):
    return arg


def deprecated(message, category=None, stacklevel=1):
    def keep(arg):
        return arg
    return keep


def assert_type(value, typ):
    return value
