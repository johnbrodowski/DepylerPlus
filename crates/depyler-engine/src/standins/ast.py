"""Stand-in for the library `ast`: reading Python source into a tree, walking the
tree, and writing it as source again, after CPython 3.12."""
import re as _re
from typing import Any, Iterator, Optional


class AST:
    def _parts(self) -> list[tuple[str, Any]]:
        return []

class _Placed(AST):
    lineno: int = 0
    col_offset: int = 0
    end_lineno: Optional[int] = None
    end_col_offset: Optional[int] = None

class mod(AST):
    pass

class stmt(_Placed):
    pass

class expr(_Placed):
    pass

class excepthandler(_Placed):
    pass

class pattern(_Placed):
    pass

class type_param(_Placed):
    pass

class expr_context(AST):
    pass

class boolop(AST):
    pass

class operator(AST):
    pass

class unaryop(AST):
    pass

class cmpop(AST):
    pass

class Module(mod):
    def __init__(self, body: list[Any], type_ignores: list[Any]) -> None:
        self.body = body
        self.type_ignores = type_ignores
    def _parts(self) -> list[tuple[str, Any]]:
        return [("body", self.body), ("type_ignores", self.type_ignores)]

class Expression(mod):
    def __init__(self, body: Any) -> None:
        self.body = body
    def _parts(self) -> list[tuple[str, Any]]:
        return [("body", self.body)]

class FunctionDef(stmt):
    def __init__(self, name: str, args: Any, body: list[Any], decorator_list: list[Any], returns: Any, type_comment: Optional[str], type_params: list[Any]) -> None:
        self.name = name
        self.args = args
        self.body = body
        self.decorator_list = decorator_list
        self.returns = returns
        self.type_comment = type_comment
        self.type_params = type_params
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name), ("args", self.args), ("body", self.body), ("decorator_list", self.decorator_list), ("returns", self.returns), ("type_comment", self.type_comment), ("type_params", self.type_params)]

class AsyncFunctionDef(stmt):
    def __init__(self, name: str, args: Any, body: list[Any], decorator_list: list[Any], returns: Any, type_comment: Optional[str], type_params: list[Any]) -> None:
        self.name = name
        self.args = args
        self.body = body
        self.decorator_list = decorator_list
        self.returns = returns
        self.type_comment = type_comment
        self.type_params = type_params
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name), ("args", self.args), ("body", self.body), ("decorator_list", self.decorator_list), ("returns", self.returns), ("type_comment", self.type_comment), ("type_params", self.type_params)]

class ClassDef(stmt):
    def __init__(self, name: str, bases: list[Any], keywords: list[Any], body: list[Any], decorator_list: list[Any], type_params: list[Any]) -> None:
        self.name = name
        self.bases = bases
        self.keywords = keywords
        self.body = body
        self.decorator_list = decorator_list
        self.type_params = type_params
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name), ("bases", self.bases), ("keywords", self.keywords), ("body", self.body), ("decorator_list", self.decorator_list), ("type_params", self.type_params)]

class Return(stmt):
    def __init__(self, value: Any = None) -> None:
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value)]

class Delete(stmt):
    def __init__(self, targets: list[Any]) -> None:
        self.targets = targets
    def _parts(self) -> list[tuple[str, Any]]:
        return [("targets", self.targets)]

class Assign(stmt):
    def __init__(self, targets: list[Any], value: Any, type_comment: Optional[str] = None) -> None:
        self.targets = targets
        self.value = value
        self.type_comment = type_comment
    def _parts(self) -> list[tuple[str, Any]]:
        return [("targets", self.targets), ("value", self.value), ("type_comment", self.type_comment)]

class TypeAlias(stmt):
    def __init__(self, name: Any, type_params: list[Any], value: Any) -> None:
        self.name = name
        self.type_params = type_params
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name), ("type_params", self.type_params), ("value", self.value)]

class AugAssign(stmt):
    def __init__(self, target: Any, op: Any, value: Any) -> None:
        self.target = target
        self.op = op
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("target", self.target), ("op", self.op), ("value", self.value)]

class AnnAssign(stmt):
    def __init__(self, target: Any, annotation: Any, value: Any, simple: int) -> None:
        self.target = target
        self.annotation = annotation
        self.value = value
        self.simple = simple
    def _parts(self) -> list[tuple[str, Any]]:
        return [("target", self.target), ("annotation", self.annotation), ("value", self.value), ("simple", self.simple)]

class For(stmt):
    def __init__(self, target: Any, iter: Any, body: list[Any], orelse: list[Any], type_comment: Optional[str] = None) -> None:
        self.target = target
        self.iter = iter
        self.body = body
        self.orelse = orelse
        self.type_comment = type_comment
    def _parts(self) -> list[tuple[str, Any]]:
        return [("target", self.target), ("iter", self.iter), ("body", self.body), ("orelse", self.orelse), ("type_comment", self.type_comment)]

class AsyncFor(stmt):
    def __init__(self, target: Any, iter: Any, body: list[Any], orelse: list[Any], type_comment: Optional[str] = None) -> None:
        self.target = target
        self.iter = iter
        self.body = body
        self.orelse = orelse
        self.type_comment = type_comment
    def _parts(self) -> list[tuple[str, Any]]:
        return [("target", self.target), ("iter", self.iter), ("body", self.body), ("orelse", self.orelse), ("type_comment", self.type_comment)]

class While(stmt):
    def __init__(self, test: Any, body: list[Any], orelse: list[Any]) -> None:
        self.test = test
        self.body = body
        self.orelse = orelse
    def _parts(self) -> list[tuple[str, Any]]:
        return [("test", self.test), ("body", self.body), ("orelse", self.orelse)]

class If(stmt):
    def __init__(self, test: Any, body: list[Any], orelse: list[Any]) -> None:
        self.test = test
        self.body = body
        self.orelse = orelse
    def _parts(self) -> list[tuple[str, Any]]:
        return [("test", self.test), ("body", self.body), ("orelse", self.orelse)]

class With(stmt):
    def __init__(self, items: list[Any], body: list[Any], type_comment: Optional[str] = None) -> None:
        self.items = items
        self.body = body
        self.type_comment = type_comment
    def _parts(self) -> list[tuple[str, Any]]:
        return [("items", self.items), ("body", self.body), ("type_comment", self.type_comment)]

class AsyncWith(stmt):
    def __init__(self, items: list[Any], body: list[Any], type_comment: Optional[str] = None) -> None:
        self.items = items
        self.body = body
        self.type_comment = type_comment
    def _parts(self) -> list[tuple[str, Any]]:
        return [("items", self.items), ("body", self.body), ("type_comment", self.type_comment)]

class Match(stmt):
    def __init__(self, subject: Any, cases: list[Any]) -> None:
        self.subject = subject
        self.cases = cases
    def _parts(self) -> list[tuple[str, Any]]:
        return [("subject", self.subject), ("cases", self.cases)]

class Raise(stmt):
    def __init__(self, exc: Any = None, cause: Any = None) -> None:
        self.exc = exc
        self.cause = cause
    def _parts(self) -> list[tuple[str, Any]]:
        return [("exc", self.exc), ("cause", self.cause)]

class Try(stmt):
    def __init__(self, body: list[Any], handlers: list[Any], orelse: list[Any], finalbody: list[Any]) -> None:
        self.body = body
        self.handlers = handlers
        self.orelse = orelse
        self.finalbody = finalbody
    def _parts(self) -> list[tuple[str, Any]]:
        return [("body", self.body), ("handlers", self.handlers), ("orelse", self.orelse), ("finalbody", self.finalbody)]

class TryStar(stmt):
    def __init__(self, body: list[Any], handlers: list[Any], orelse: list[Any], finalbody: list[Any]) -> None:
        self.body = body
        self.handlers = handlers
        self.orelse = orelse
        self.finalbody = finalbody
    def _parts(self) -> list[tuple[str, Any]]:
        return [("body", self.body), ("handlers", self.handlers), ("orelse", self.orelse), ("finalbody", self.finalbody)]

class Assert(stmt):
    def __init__(self, test: Any, msg: Any = None) -> None:
        self.test = test
        self.msg = msg
    def _parts(self) -> list[tuple[str, Any]]:
        return [("test", self.test), ("msg", self.msg)]

class Import(stmt):
    def __init__(self, names: list[Any]) -> None:
        self.names = names
    def _parts(self) -> list[tuple[str, Any]]:
        return [("names", self.names)]

class ImportFrom(stmt):
    def __init__(self, module: Optional[str], names: list[Any], level: Optional[int] = None) -> None:
        self.module = module
        self.names = names
        self.level = level
    def _parts(self) -> list[tuple[str, Any]]:
        return [("module", self.module), ("names", self.names), ("level", self.level)]

class Global(stmt):
    def __init__(self, names: list[str]) -> None:
        self.names = names
    def _parts(self) -> list[tuple[str, Any]]:
        return [("names", self.names)]

class Nonlocal(stmt):
    def __init__(self, names: list[str]) -> None:
        self.names = names
    def _parts(self) -> list[tuple[str, Any]]:
        return [("names", self.names)]

class Expr(stmt):
    def __init__(self, value: Any) -> None:
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value)]

class Pass(stmt):
    pass

class Break(stmt):
    pass

class Continue(stmt):
    pass

class BoolOp(expr):
    def __init__(self, op: Any, values: list[Any]) -> None:
        self.op = op
        self.values = values
    def _parts(self) -> list[tuple[str, Any]]:
        return [("op", self.op), ("values", self.values)]

class NamedExpr(expr):
    def __init__(self, target: Any, value: Any) -> None:
        self.target = target
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("target", self.target), ("value", self.value)]

class BinOp(expr):
    def __init__(self, left: Any, op: Any, right: Any) -> None:
        self.left = left
        self.op = op
        self.right = right
    def _parts(self) -> list[tuple[str, Any]]:
        return [("left", self.left), ("op", self.op), ("right", self.right)]

class UnaryOp(expr):
    def __init__(self, op: Any, operand: Any) -> None:
        self.op = op
        self.operand = operand
    def _parts(self) -> list[tuple[str, Any]]:
        return [("op", self.op), ("operand", self.operand)]

class Lambda(expr):
    def __init__(self, args: Any, body: Any) -> None:
        self.args = args
        self.body = body
    def _parts(self) -> list[tuple[str, Any]]:
        return [("args", self.args), ("body", self.body)]

class IfExp(expr):
    def __init__(self, test: Any, body: Any, orelse: Any) -> None:
        self.test = test
        self.body = body
        self.orelse = orelse
    def _parts(self) -> list[tuple[str, Any]]:
        return [("test", self.test), ("body", self.body), ("orelse", self.orelse)]

class Dict(expr):
    def __init__(self, keys: list[Any], values: list[Any]) -> None:
        self.keys = keys
        self.values = values
    def _parts(self) -> list[tuple[str, Any]]:
        return [("keys", self.keys), ("values", self.values)]

class Set(expr):
    def __init__(self, elts: list[Any]) -> None:
        self.elts = elts
    def _parts(self) -> list[tuple[str, Any]]:
        return [("elts", self.elts)]

class ListComp(expr):
    def __init__(self, elt: Any, generators: list[Any]) -> None:
        self.elt = elt
        self.generators = generators
    def _parts(self) -> list[tuple[str, Any]]:
        return [("elt", self.elt), ("generators", self.generators)]

class SetComp(expr):
    def __init__(self, elt: Any, generators: list[Any]) -> None:
        self.elt = elt
        self.generators = generators
    def _parts(self) -> list[tuple[str, Any]]:
        return [("elt", self.elt), ("generators", self.generators)]

class DictComp(expr):
    def __init__(self, key: Any, value: Any, generators: list[Any]) -> None:
        self.key = key
        self.value = value
        self.generators = generators
    def _parts(self) -> list[tuple[str, Any]]:
        return [("key", self.key), ("value", self.value), ("generators", self.generators)]

class GeneratorExp(expr):
    def __init__(self, elt: Any, generators: list[Any]) -> None:
        self.elt = elt
        self.generators = generators
    def _parts(self) -> list[tuple[str, Any]]:
        return [("elt", self.elt), ("generators", self.generators)]

class Await(expr):
    def __init__(self, value: Any) -> None:
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value)]

class Yield(expr):
    def __init__(self, value: Any = None) -> None:
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value)]

class YieldFrom(expr):
    def __init__(self, value: Any) -> None:
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value)]

class Compare(expr):
    def __init__(self, left: Any, ops: list[Any], comparators: list[Any]) -> None:
        self.left = left
        self.ops = ops
        self.comparators = comparators
    def _parts(self) -> list[tuple[str, Any]]:
        return [("left", self.left), ("ops", self.ops), ("comparators", self.comparators)]

class Call(expr):
    def __init__(self, func: Any, args: list[Any], keywords: list[Any]) -> None:
        self.func = func
        self.args = args
        self.keywords = keywords
    def _parts(self) -> list[tuple[str, Any]]:
        return [("func", self.func), ("args", self.args), ("keywords", self.keywords)]

class FormattedValue(expr):
    def __init__(self, value: Any, conversion: int, format_spec: Any = None) -> None:
        self.value = value
        self.conversion = conversion
        self.format_spec = format_spec
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value), ("conversion", self.conversion), ("format_spec", self.format_spec)]

class JoinedStr(expr):
    def __init__(self, values: list[Any]) -> None:
        self.values = values
    def _parts(self) -> list[tuple[str, Any]]:
        return [("values", self.values)]

class Constant(expr):
    def __init__(self, value: Any, kind: Optional[str] = None) -> None:
        self.value = value
        self.kind = kind
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value), ("kind", self.kind)]

class Attribute(expr):
    def __init__(self, value: Any, attr: str, ctx: Any) -> None:
        self.value = value
        self.attr = attr
        self.ctx = ctx
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value), ("attr", self.attr), ("ctx", self.ctx)]

class Subscript(expr):
    def __init__(self, value: Any, slice: Any, ctx: Any) -> None:
        self.value = value
        self.slice = slice
        self.ctx = ctx
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value), ("slice", self.slice), ("ctx", self.ctx)]

class Starred(expr):
    def __init__(self, value: Any, ctx: Any) -> None:
        self.value = value
        self.ctx = ctx
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value), ("ctx", self.ctx)]

class Name(expr):
    def __init__(self, id: str, ctx: Any) -> None:
        self.id = id
        self.ctx = ctx
    def _parts(self) -> list[tuple[str, Any]]:
        return [("id", self.id), ("ctx", self.ctx)]

class List(expr):
    def __init__(self, elts: list[Any], ctx: Any) -> None:
        self.elts = elts
        self.ctx = ctx
    def _parts(self) -> list[tuple[str, Any]]:
        return [("elts", self.elts), ("ctx", self.ctx)]

class Tuple(expr):
    def __init__(self, elts: list[Any], ctx: Any) -> None:
        self.elts = elts
        self.ctx = ctx
    def _parts(self) -> list[tuple[str, Any]]:
        return [("elts", self.elts), ("ctx", self.ctx)]

class Slice(expr):
    def __init__(self, lower: Any = None, upper: Any = None, step: Any = None) -> None:
        self.lower = lower
        self.upper = upper
        self.step = step
    def _parts(self) -> list[tuple[str, Any]]:
        return [("lower", self.lower), ("upper", self.upper), ("step", self.step)]

class Load(expr_context):
    pass

class Store(expr_context):
    pass

class Del(expr_context):
    pass

class And(boolop):
    pass

class Or(boolop):
    pass

class Add(operator):
    pass

class Sub(operator):
    pass

class Mult(operator):
    pass

class MatMult(operator):
    pass

class Div(operator):
    pass

class Mod(operator):
    pass

class Pow(operator):
    pass

class LShift(operator):
    pass

class RShift(operator):
    pass

class BitOr(operator):
    pass

class BitXor(operator):
    pass

class BitAnd(operator):
    pass

class FloorDiv(operator):
    pass

class Invert(unaryop):
    pass

class Not(unaryop):
    pass

class UAdd(unaryop):
    pass

class USub(unaryop):
    pass

class Eq(cmpop):
    pass

class NotEq(cmpop):
    pass

class Lt(cmpop):
    pass

class LtE(cmpop):
    pass

class Gt(cmpop):
    pass

class GtE(cmpop):
    pass

class Is(cmpop):
    pass

class IsNot(cmpop):
    pass

class In(cmpop):
    pass

class NotIn(cmpop):
    pass

class comprehension(AST):
    def __init__(self, target: Any, iter: Any, ifs: list[Any], is_async: int) -> None:
        self.target = target
        self.iter = iter
        self.ifs = ifs
        self.is_async = is_async
    def _parts(self) -> list[tuple[str, Any]]:
        return [("target", self.target), ("iter", self.iter), ("ifs", self.ifs), ("is_async", self.is_async)]

class ExceptHandler(excepthandler):
    def __init__(self, type: Any, name: Optional[str], body: list[Any]) -> None:
        self.type = type
        self.name = name
        self.body = body
    def _parts(self) -> list[tuple[str, Any]]:
        return [("type", self.type), ("name", self.name), ("body", self.body)]

class arguments(AST):
    def __init__(self, posonlyargs: list[Any], args: list[Any], vararg: Any, kwonlyargs: list[Any], kw_defaults: list[Any], kwarg: Any, defaults: list[Any]) -> None:
        self.posonlyargs = posonlyargs
        self.args = args
        self.vararg = vararg
        self.kwonlyargs = kwonlyargs
        self.kw_defaults = kw_defaults
        self.kwarg = kwarg
        self.defaults = defaults
    def _parts(self) -> list[tuple[str, Any]]:
        return [("posonlyargs", self.posonlyargs), ("args", self.args), ("vararg", self.vararg), ("kwonlyargs", self.kwonlyargs), ("kw_defaults", self.kw_defaults), ("kwarg", self.kwarg), ("defaults", self.defaults)]

class arg(_Placed):
    def __init__(self, arg: str, annotation: Any = None, type_comment: Optional[str] = None) -> None:
        self.arg = arg
        self.annotation = annotation
        self.type_comment = type_comment
    def _parts(self) -> list[tuple[str, Any]]:
        return [("arg", self.arg), ("annotation", self.annotation), ("type_comment", self.type_comment)]

class keyword(_Placed):
    def __init__(self, arg: Optional[str], value: Any) -> None:
        self.arg = arg
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("arg", self.arg), ("value", self.value)]

class alias(_Placed):
    def __init__(self, name: str, asname: Optional[str] = None) -> None:
        self.name = name
        self.asname = asname
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name), ("asname", self.asname)]

class withitem(AST):
    def __init__(self, context_expr: Any, optional_vars: Any = None) -> None:
        self.context_expr = context_expr
        self.optional_vars = optional_vars
    def _parts(self) -> list[tuple[str, Any]]:
        return [("context_expr", self.context_expr), ("optional_vars", self.optional_vars)]

class match_case(AST):
    def __init__(self, pattern: Any, guard: Any, body: list[Any]) -> None:
        self.pattern = pattern
        self.guard = guard
        self.body = body
    def _parts(self) -> list[tuple[str, Any]]:
        return [("pattern", self.pattern), ("guard", self.guard), ("body", self.body)]

class MatchValue(pattern):
    def __init__(self, value: Any) -> None:
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value)]

class MatchSingleton(pattern):
    def __init__(self, value: Any) -> None:
        self.value = value
    def _parts(self) -> list[tuple[str, Any]]:
        return [("value", self.value)]

class MatchSequence(pattern):
    def __init__(self, patterns: list[Any]) -> None:
        self.patterns = patterns
    def _parts(self) -> list[tuple[str, Any]]:
        return [("patterns", self.patterns)]

class MatchMapping(pattern):
    def __init__(self, keys: list[Any], patterns: list[Any], rest: Optional[str] = None) -> None:
        self.keys = keys
        self.patterns = patterns
        self.rest = rest
    def _parts(self) -> list[tuple[str, Any]]:
        return [("keys", self.keys), ("patterns", self.patterns), ("rest", self.rest)]

class MatchClass(pattern):
    def __init__(self, cls: Any, patterns: list[Any], kwd_attrs: list[str], kwd_patterns: list[Any]) -> None:
        self.cls = cls
        self.patterns = patterns
        self.kwd_attrs = kwd_attrs
        self.kwd_patterns = kwd_patterns
    def _parts(self) -> list[tuple[str, Any]]:
        return [("cls", self.cls), ("patterns", self.patterns), ("kwd_attrs", self.kwd_attrs), ("kwd_patterns", self.kwd_patterns)]

class MatchStar(pattern):
    def __init__(self, name: Optional[str] = None) -> None:
        self.name = name
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name)]

class MatchAs(pattern):
    def __init__(self, pattern: Any = None, name: Optional[str] = None) -> None:
        self.pattern = pattern
        self.name = name
    def _parts(self) -> list[tuple[str, Any]]:
        return [("pattern", self.pattern), ("name", self.name)]

class MatchOr(pattern):
    def __init__(self, patterns: list[Any]) -> None:
        self.patterns = patterns
    def _parts(self) -> list[tuple[str, Any]]:
        return [("patterns", self.patterns)]

class TypeVar(type_param):
    def __init__(self, name: str, bound: Any = None) -> None:
        self.name = name
        self.bound = bound
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name), ("bound", self.bound)]

class ParamSpec(type_param):
    def __init__(self, name: str) -> None:
        self.name = name
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name)]

class TypeVarTuple(type_param):
    def __init__(self, name: str) -> None:
        self.name = name
    def _parts(self) -> list[tuple[str, Any]]:
        return [("name", self.name)]

class _ast_Ellipsis(Constant):
    pass


class ellipsis:
    """What the constant `...` holds here."""
    def __repr__(self) -> str:
        return "Ellipsis"


_KEYWORDS = frozenset(
    "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield".split()
)
_AFTER_NUMBER = ("and", "else", "for", "if", "in", "is", "not", "or")
_NAME = _re.compile(r"[^\W\d]\w*")
_NUMBER = _re.compile(
    r"0[xX](?:_?[0-9a-fA-F])+|0[bB](?:_?[01])+|0[oO](?:_?[0-7])+"
    r"|(?:[0-9](?:_?[0-9])*\.(?:[0-9](?:_?[0-9])*)?|\.[0-9](?:_?[0-9])*)(?:[eE][-+]?[0-9](?:_?[0-9])*)?[jJ]?"
    r"|[0-9](?:_?[0-9])*[eE][-+]?[0-9](?:_?[0-9])*[jJ]?|[0-9](?:_?[0-9])*[jJ]?"
)
_OPERATOR = _re.compile(r"\*\*=|//=|>>=|<<=|\.\.\.|->|:=|\+=|-=|\*=|/=|%=|&=|\|=|\^=|@=|==|!=|<=|>=|\*\*|//|>>|<<|[-+*/%&|^~<>()\[\]{},:.;=@]")
_QUOTE = _re.compile(r"([a-zA-Z]{0,2})('''|\"\"\"|'|\")")
_PREFIXES = ("", "r", "u", "b", "f", "br", "rb", "fr", "rf")
_CLOSES = {")": "(", "]": "[", "}": "{"}


def _operator(text: str) -> Any:
    if text == "+":
        return Add()
    if text == "-":
        return Sub()
    if text == "*":
        return Mult()
    if text == "/":
        return Div()
    if text == "//":
        return FloorDiv()
    if text == "%":
        return Mod()
    if text == "@":
        return MatMult()
    if text == "**":
        return Pow()
    if text == "<<":
        return LShift()
    if text == ">>":
        return RShift()
    if text == "|":
        return BitOr()
    if text == "^":
        return BitXor()
    return BitAnd()


def _wrong(message: str, line: int) -> SyntaxError:
    return SyntaxError(f"{message} (<unknown>, line {line})")


class _Token:
    """`kind` is name, keyword, number, string, op, newline, indent, dedent, end,
    or one of the pieces of an f-string: fstart, ftext, fend."""
    def __init__(self, kind: str, text: str, line: int, col: int, end_line: int, end_col: int) -> None:
        self.kind = kind
        self.text = text
        self.line = line
        self.col = col
        self.end_line = end_line
        self.end_col = end_col


class _Formatted:
    """An f-string being read: where its replacement fields begin and end."""
    def __init__(self, quote: str, raw: bool, line: int) -> None:
        self.quote = quote
        self.raw = raw
        self.line = line
        # one for each replacement field that is open: the brackets open around it
        self.fields: list[int] = []
        # whether what is read now is text, for the string and for each open field
        self.texts: list[bool] = [True]


class _Tokens:
    def __init__(self, source: str) -> None:
        if "\0" in source:
            raise SyntaxError("source code string cannot contain null bytes")
        source = source.replace("\r\n", "\n").replace("\r", "\n")
        if source.startswith("\ufeff"):
            source = source[1:]
        self.lines: list[str] = [line + "\n" for line in source.split("\n")]
        if self.lines[-1] == "\n":
            self.lines.pop()
        self.row = 0
        self.at = 0
        self.made: list[_Token] = []
        self.open: list[str] = []
        self.formatted: list[_Formatted] = []
        self.read()

    def col(self, row: int, at: int) -> int:
        """Columns are counted in the bytes of UTF-8."""
        line = self.lines[row] if row < len(self.lines) else ""
        return at if line.isascii() else len(line[:at].encode("utf-8"))

    def add(self, kind: str, text: str, row: int, at: int) -> None:
        """A token from the place given to where reading is now."""
        self.made.append(_Token(kind, text, row + 1, self.col(row, at), self.row + 1, self.col(self.row, self.at)))

    def read(self) -> None:
        indents = [0]
        others = [0]
        fresh = True
        while self.row < len(self.lines):
            if fresh and not self.open and not self.formatted:
                fresh = self.indent(self.lines[self.row], indents, others)
                if fresh:
                    continue
            line = self.lines[self.row]
            if self.formatted and self.formatted[-1].texts[-1]:
                self.text()
                continue
            at = self.at
            while line[at] in " \t\f":
                at += 1
            self.at = at
            char = line[at]
            if char == "#":
                at = len(line) - 1
                char = "\n"
                self.at = at
            if char == "\n":
                if not self.open and not self.formatted:
                    self.at += 1
                    self.add("newline", "", self.row, at)
                    fresh = True
                self.row += 1
                self.at = 0
            elif char == "\\":
                if line[at + 1] != "\n":
                    raise _wrong("unexpected character after line continuation character", self.row + 1)
                self.row += 1
                self.at = 0
                if self.row >= len(self.lines):
                    raise _wrong("unexpected EOF while parsing", self.row)
            else:
                self.token(line, at, char)
        if self.formatted:
            raise _wrong("unterminated f-string literal", self.formatted[-1].line)
        if self.open:
            raise _wrong(f"'{self.open[-1]}' was never closed", self.row)
        if self.made and self.made[-1].kind not in ("newline", "dedent"):
            self.add("newline", "", self.row, 0)
        for _ in indents[1:]:
            self.add("dedent", "", self.row, 0)
        self.add("end", "", self.row, 0)

    def indent(self, line: str, indents: list[int], others: list[int]) -> bool:
        """Work out how deep a new line is; whether it has nothing on it."""
        width = 0
        # the width with a tab taken as one column, to refuse a muddle of both
        other = 0
        # the width ahead of a backslash that goes on to the next line
        first = 0
        at = 0
        while line[at] in " \t\f\\":
            if line[at] == " ":
                width += 1
                other += 1
            elif line[at] == "\t":
                width = (width // 8 + 1) * 8
                other += 1
            elif line[at] == "\\":
                if line[at + 1] != "\n" or self.row + 1 >= len(self.lines):
                    break
                first = first if first else width
                self.row += 1
                line = self.lines[self.row]
                at = 0
                continue
            else:
                width = 0
                other = 0
            at += 1
        if line[at] in "#\n":
            self.row += 1
            return True
        self.at = at
        if first:
            width = first
            other = first
        if width == indents[-1]:
            if other != others[-1]:
                raise TabError(f"inconsistent use of tabs and spaces in indentation (<unknown>, line {self.row + 1})")
        elif width > indents[-1]:
            if other <= others[-1]:
                raise TabError(f"inconsistent use of tabs and spaces in indentation (<unknown>, line {self.row + 1})")
            indents.append(width)
            others.append(other)
            self.add("indent", "", self.row, at)
        else:
            while width < indents[-1]:
                indents.pop()
                others.pop()
                self.add("dedent", "", self.row, at)
            if width != indents[-1]:
                raise IndentationError(f"unindent does not match any outer indentation level (<unknown>, line {self.row + 1})")
            if other != others[-1]:
                raise TabError(f"inconsistent use of tabs and spaces in indentation (<unknown>, line {self.row + 1})")
        return False

    def token(self, line: str, at: int, char: str) -> None:
        if char.isalpha() or char in "'\"":
            quoted = _QUOTE.match(line, at)
            if quoted is not None and quoted.group(1).lower() in _PREFIXES:
                self.string(quoted.group(1).lower(), quoted.group(2), at, quoted.end())
                return
        named = _NAME.match(line, at)
        if named is not None:
            self.at = named.end()
            word = named.group()
            if not word.isascii():
                _plain_name(word)
            self.add("keyword" if word in _KEYWORDS else "name", word, self.row, at)
            return
        if char.isdigit() or (char == "." and line[at + 1].isdigit()):
            self.number(line, at)
            return
        if self.formatted and self.field_end(line, at, char):
            return
        found = _OPERATOR.match(line, at)
        if found is None:
            if char == "!":
                raise _wrong("invalid syntax", self.row + 1)
            if char.isprintable():
                raise _wrong(f"invalid character '{char}' (U+{ord(char):04X})", self.row + 1)
            raise _wrong(f"invalid non-printable character U+{ord(char):04X}", self.row + 1)
        text = found.group()
        self.at = found.end()
        if text in "([{":
            self.open.append(text)
        elif text in ")]}":
            if not self.open:
                raise _wrong(f"unmatched '{text}'", self.row + 1)
            if self.open[-1] != _CLOSES[text]:
                raise _wrong(f"closing parenthesis '{text}' does not match opening parenthesis '{self.open[-1]}'", self.row + 1)
            self.open.pop()
        self.add("op", text, self.row, at)

    def number(self, line: str, at: int) -> None:
        found = _NUMBER.match(line, at)
        if found is None:
            raise _wrong("invalid decimal literal", self.row + 1)
        text = found.group()
        self.at = found.end()
        plain = text.replace("_", "")
        if plain.isdigit() and plain[0] == "0" and plain.strip("0"):
            raise _wrong("leading zeros in decimal integer literals are not permitted; use an 0o prefix for octal integers", self.row + 1)
        after = _NAME.match(line, self.at)
        if line[self.at].isdigit() or (line[self.at] == "_") or (after is not None and not after.group().startswith(("and", "else", "for", "if", "in", "is", "not", "or"))):
            raise _wrong("invalid decimal literal", self.row + 1)
        self.add("number", text, self.row, at)

    def string(self, prefix: str, quote: str, at: int, inside: int) -> None:
        row = self.row
        if "f" in prefix:
            self.at = inside
            self.add("fstart", prefix, row, at)
            self.formatted.append(_Formatted(quote, "r" in prefix, row + 1))
            return
        self.at = inside
        while True:
            line = self.lines[self.row]
            char = line[self.at]
            if char == "\\":
                self.at += 2
            elif line.startswith(quote, self.at):
                self.at += len(quote)
                break
            elif char == "\n" and len(quote) == 1:
                raise _wrong(f"unterminated string literal (detected at line {self.row + 1})", self.row + 1)
            else:
                self.at += 1
            if self.at >= len(line):
                self.row += 1
                self.at = 0
                if self.row >= len(self.lines):
                    if len(quote) == 3:
                        raise _wrong(f"unterminated triple-quoted string literal (detected at line {self.row})", row + 1)
                    raise _wrong(f"unterminated string literal (detected at line {self.row})", self.row)
        self.add("string", self.between(row, at), row, at)

    def between(self, row: int, at: int) -> str:
        """The source from the place given to where reading is now."""
        if row == self.row:
            return self.lines[row][at : self.at]
        return self.lines[row][at:] + "".join(self.lines[row + 1 : self.row]) + self.lines[self.row][: self.at]

    def text(self) -> None:
        """Text of an f-string, up to a replacement field or its end."""
        now = self.formatted[-1]
        row = self.row
        at = self.at
        spec = len(now.fields) > 0
        parts: list[str] = []
        while True:
            line = self.lines[self.row]
            char = line[self.at]
            if line.startswith(now.quote, self.at):
                if spec:
                    raise _wrong("f-string: expecting '}'", self.row + 1)
                self.middle("".join(parts), row, at)
                start = self.at
                self.at += len(now.quote)
                self.add("fend", "", self.row, start)
                self.formatted.pop()
                return
            if char == "{" or char == "}":
                if line[self.at + 1] == char and not spec:
                    self.at += 2
                    parts.append(char)
                    self.middle("".join(parts), row, at)
                    parts = []
                    row = self.row
                    at = self.at
                    continue
                if char == "}" and not spec:
                    raise _wrong("f-string: single '}' is not allowed", self.row + 1)
                self.middle("".join(parts), row, at)
                start = self.at
                self.at += 1
                self.add("op", char, self.row, start)
                if char == "{":
                    now.fields.append(len(self.open))
                    now.texts.append(False)
                else:
                    now.fields.pop()
                    now.texts.pop()
                return
            if char == "\n" and len(now.quote) == 1:
                if spec:
                    # a format may end with the line
                    self.middle("".join(parts), row, at)
                    now.texts[-1] = False
                    return
                raise _wrong(f"unterminated f-string literal (detected at line {self.row + 1})", now.line)
            if char == "\\" and not (line[self.at + 1] in "{}"):
                if not now.raw and line.startswith("N{", self.at + 1):
                    close = line.find("}", self.at)
                    if close < 0:
                        raise _wrong("(unicode error) 'unicodeescape' codec can't decode bytes: malformed \\N character escape", self.row + 1)
                    parts.append(line[self.at : close + 1])
                    self.at = close + 1
                else:
                    parts.append(line[self.at : self.at + 2])
                    self.at += 2
            else:
                parts.append(char)
                self.at += 1
            if self.at >= len(line):
                self.row += 1
                self.at = 0
                if self.row >= len(self.lines):
                    raise _wrong(f"unterminated triple-quoted f-string literal (detected at line {self.row})", now.line)

    def middle(self, text: str, row: int, at: int) -> None:
        if text:
            self.add("ftext", text, row, at)

    def field_end(self, line: str, at: int, char: str) -> bool:
        """What ends the expression of a replacement field."""
        now = self.formatted[-1]
        if not now.fields or len(self.open) != now.fields[-1]:
            return False
        if char == "}":
            self.at += 1
            self.add("op", "}", self.row, at)
            now.fields.pop()
            now.texts.pop()
            return True
        if char == ":":
            self.at += 1
            self.add("op", ":", self.row, at)
            now.texts[-1] = True
            return True
        if char == "!" and line[at + 1] != "=":
            self.at += 1
            self.add("op", "!", self.row, at)
            return True
        return False


def _plain_name(word: str) -> None:
    """Python puts names into one normal form, which these letters are in already."""
    for char in word:
        code = ord(char)
        known = code < 128 or 0xC0 <= code <= 0x131 or 0x14A <= code <= 0x17E or 0x391 <= code <= 0x3CF or 0x400 <= code <= 0x4FF
        if not (known or 0x3041 <= code <= 0x3096 or 0x30A1 <= code <= 0x30FA or 0x4E00 <= code <= 0x9FFF):
            __depyler_stop__(f"ast: the letter {char} in a name is not supported")


_SIMPLE = {"n": "\n", "t": "\t", "r": "\r", "\\": "\\", "'": "'", '"': '"', "a": "\a", "b": "\b", "f": "\f", "v": "\v", "\n": ""}


def _unescaped(text: str, binary: bool, line: int) -> str:
    """The text with its escapes worked out; for bytes, one character for each."""
    if "\\" not in text:
        return text
    parts: list[str] = []
    at = 0
    while True:
        slash = text.find("\\", at)
        if slash < 0:
            parts.append(text[at:])
            return "".join(parts)
        parts.append(text[at:slash])
        if slash + 1 == len(text):
            # before a replacement field of an f-string
            parts.append("\\")
            return "".join(parts)
        char = text[slash + 1]
        at = slash + 2
        if char in _SIMPLE:
            parts.append(_SIMPLE[char])
        elif char in "01234567":
            digits = char
            while len(digits) < 3 and at < len(text) and text[at] in "01234567":
                digits += text[at]
                at += 1
            parts.append(chr(int(digits, 8) % 256 if binary else int(digits, 8)))
        elif char == "x" or (char in "uU" and not binary):
            size = 2 if char == "x" else 4 if char == "u" else 8
            digits = text[at : at + size]
            if len(digits) < size or digits.strip("0123456789abcdefABCDEF"):
                shown = "XX" if size == 2 else "XXXX" if size == 4 else "XXXXXXXX"
                if binary:
                    raise _wrong("(value error) invalid \\x escape at position " + str(slash), line)
                raise _wrong(f"(unicode error) 'unicodeescape' codec can't decode bytes: truncated \\{char}{shown} escape", line)
            code = int(digits, 16)
            if code > 0x10FFFF:
                raise _wrong("(unicode error) 'unicodeescape' codec can't decode bytes: illegal Unicode character", line)
            if 0xD800 <= code <= 0xDFFF:
                __depyler_stop__("ast: half a surrogate pair in a string is not supported")
            parts.append(chr(code))
            at += size
        elif char == "N" and not binary:
            __depyler_stop__("ast: a character written by its name is not supported")
        else:
            parts.append("\\" + char)


def _number(text: str) -> Any:
    plain = text.replace("_", "").lower()
    if plain.startswith("0x"):
        return int(plain[2:], 16)
    if plain.startswith("0o"):
        return int(plain[2:], 8)
    if plain.startswith("0b"):
        return int(plain[2:], 2)
    if plain.endswith("j"):
        __depyler_stop__("ast: complex numbers are not supported")
    if "." in plain or "e" in plain:
        return float(plain)
    return int(plain)


class _Parser:
    def __init__(self, source: str) -> None:
        self.lines = _Tokens(source)
        self.tokens: list[_Token] = self.lines.made
        self.at = 0
        self.now: _Token = self.tokens[0]

    # ---- tokens ----

    def step(self) -> _Token:
        token = self.now
        if self.at + 1 < len(self.tokens):
            self.at += 1
            self.now = self.tokens[self.at]
        return token

    def back(self, at: int) -> None:
        self.at = at
        self.now = self.tokens[at]

    def after(self) -> _Token:
        return self.tokens[min(self.at + 1, len(self.tokens) - 1)]

    def op(self, text: str) -> bool:
        return self.now.kind == "op" and self.now.text == text

    def word(self, text: str) -> bool:
        return self.now.kind == "keyword" and self.now.text == text

    def take(self, text: str) -> bool:
        """Go past this operator or keyword if it is next."""
        if self.now.text == text and self.now.kind in ("op", "keyword"):
            self.step()
            return True
        return False

    def need(self, text: str) -> None:
        if not self.take(text):
            raise self.wrong("expected ':'" if text == ":" else "invalid syntax")

    def name(self) -> str:
        if self.now.kind != "name":
            raise self.wrong("invalid syntax")
        return self.step().text

    def wrong(self, message: str) -> SyntaxError:
        if message == "invalid syntax" and self.now.kind == "indent":
            return IndentationError(f"unexpected indent (<unknown>, line {self.now.line})")
        return _wrong(message, self.now.line)

    def put(self, node: _Placed, start: _Token) -> Any:
        """Say where a node is: from the token given to the last one read."""
        at = self.at - 1
        while at > 0 and self.tokens[at].kind in ("newline", "indent", "dedent"):
            at -= 1
        last = self.tokens[at]
        node.lineno = start.line
        node.col_offset = start.col
        node.end_lineno = last.end_line
        node.end_col_offset = last.end_col
        return node

    # ---- statements ----

    def module(self) -> Module:
        body: list[Any] = []
        while self.now.kind != "end":
            self.statement(body)
        return Module(body, [])

    def only_expression(self) -> Expression:
        # blanks before an expression are no indent
        if self.now.kind == "indent":
            self.step()
        value = self.expressions()
        while self.now.kind in ("newline", "dedent"):
            self.step()
        if self.now.kind != "end":
            raise self.wrong("invalid syntax")
        return Expression(value)

    def block(self, after: str) -> list[Any]:
        self.need(":")
        body: list[Any] = []
        if self.now.kind != "newline":
            self.simple_line(body)
            return body
        self.step()
        if self.now.kind != "indent":
            raise IndentationError(f"expected an indented block after {after} (<unknown>, line {self.now.line})")
        self.step()
        while self.now.kind != "dedent":
            self.statement(body)
        self.step()
        return body

    def statement(self, body: list[Any]) -> None:
        start = self.now
        if start.kind == "op" and start.text == "@":
            body.append(self.decorated())
        elif start.kind == "keyword" and start.text in ("if", "while", "for", "try", "with", "def", "class", "async"):
            body.append(self.compound(start))
        elif start.kind == "name" and start.text == "match":
            at = self.at
            made = self.match()
            if made is None:
                self.back(at)
                self.simple_line(body)
            else:
                body.append(made)
        else:
            self.simple_line(body)

    def compound(self, start: _Token) -> Any:
        word = self.step().text
        if word == "if":
            return self.if_rest(start)
        if word == "while":
            test = self.named()
            body = self.block("'while' statement")
            return self.put(While(test, body, self.otherwise()), start)
        if word == "for":
            return self.for_rest(start, False)
        if word == "with":
            return self.with_rest(start, False)
        if word == "try":
            return self.try_rest(start)
        if word == "def":
            return self.def_rest(start, [], False)
        if word == "class":
            return self.class_rest(start, [])
        if self.take("def"):
            return self.def_rest(start, [], True)
        if self.take("for"):
            return self.for_rest(start, True)
        if self.take("with"):
            return self.with_rest(start, True)
        raise self.wrong("invalid syntax")

    def decorated(self) -> Any:
        decorators: list[Any] = []
        while self.take("@"):
            decorators.append(self.named())
            self.line_end()
        start = self.now
        if self.take("class"):
            return self.class_rest(start, decorators)
        later = self.take("async")
        if not self.take("def"):
            raise self.wrong("invalid syntax")
        return self.def_rest(start, decorators, later)

    def line_end(self) -> None:
        if self.now.kind != "newline":
            raise self.wrong("invalid syntax")
        self.step()

    def otherwise(self) -> list[Any]:
        if self.take("else"):
            return self.block("'else' statement")
        return []

    def if_rest(self, start: _Token) -> Any:
        test = self.named()
        body = self.block("'if' statement")
        again = self.now
        if self.take("elif"):
            return self.put(If(test, body, [self.if_rest(again)]), start)
        return self.put(If(test, body, self.otherwise()), start)

    def for_rest(self, start: _Token, later: bool) -> Any:
        target = self.targets()
        self.need("in")
        items = self.star_expressions()
        body = self.block("'for' statement")
        rest = self.otherwise()
        if later:
            return self.put(AsyncFor(target, items, body, rest, None), start)
        return self.put(For(target, items, body, rest, None), start)

    def with_rest(self, start: _Token, later: bool) -> Any:
        at = self.at
        items: list[Any] = []
        try:
            self.need("(")
            while not self.op(")"):
                items.append(self.with_item())
                if not self.take(","):
                    break
            self.need(")")
            if not self.op(":") or not items:
                raise self.wrong("invalid syntax")
        except SyntaxError:
            self.back(at)
            items = [self.with_item()]
            while self.take(","):
                items.append(self.with_item())
        body = self.block("'with' statement")
        if later:
            return self.put(AsyncWith(items, body, None), start)
        return self.put(With(items, body, None), start)

    def with_item(self) -> Any:
        value = self.expression()
        if not self.take("as"):
            return withitem(value, None)
        target = self.target()
        if not (self.op(",") or self.op(")") or self.op(":")):
            raise self.wrong("invalid syntax")
        return withitem(value, target)

    def try_rest(self, start: _Token) -> Any:
        body = self.block("'try' statement")
        handlers: list[Any] = []
        star = False
        while True:
            first = self.now
            if not self.take("except"):
                break
            starred = self.take("*")
            if handlers and starred != star:
                raise self.wrong("cannot have both 'except' and 'except*' on the same 'try'")
            star = starred
            kind: Any = None
            name: Optional[str] = None
            if not self.op(":") or star:
                kind = self.expression()
                if self.op(","):
                    raise self.wrong("multiple exception types must be parenthesized")
                if self.take("as"):
                    name = self.name()
            caught = self.block("'except*' statement" if star else "'except' statement")
            handlers.append(self.put(ExceptHandler(kind, name, caught), first))
        rest = self.otherwise() if handlers else []
        last: list[Any] = []
        if self.take("finally"):
            last = self.block("'finally' statement")
        elif not handlers:
            raise self.wrong("expected 'except' or 'finally' block")
        if star:
            return self.put(TryStar(body, handlers, rest, last), start)
        return self.put(Try(body, handlers, rest, last), start)

    def def_rest(self, start: _Token, decorators: list[Any], later: bool) -> Any:
        name = self.name()
        kinds = self.type_params()
        self.need("(")
        given = self.arguments(")", True)
        self.need(")")
        returns: Any = None
        if self.take("->"):
            returns = self.expression()
        body = self.block("function definition")
        if later:
            return self.put(AsyncFunctionDef(name, given, body, decorators, returns, None, kinds), start)
        return self.put(FunctionDef(name, given, body, decorators, returns, None, kinds), start)

    def class_rest(self, start: _Token, decorators: list[Any]) -> Any:
        name = self.name()
        kinds = self.type_params()
        bases: list[Any] = []
        keywords: list[Any] = []
        if self.take("("):
            self.call_arguments(bases, keywords)
        body = self.block("class definition")
        return self.put(ClassDef(name, bases, keywords, body, decorators, kinds), start)

    def type_params(self) -> list[Any]:
        made: list[Any] = []
        if not self.take("["):
            return made
        while True:
            start = self.now
            if self.take("**"):
                made.append(self.put(ParamSpec(self.name()), start))
            elif self.take("*"):
                made.append(self.put(TypeVarTuple(self.name()), start))
            else:
                name = self.name()
                bound: Any = self.expression() if self.take(":") else None
                made.append(self.put(TypeVar(name, bound), start))
            if not self.take(",") or self.op("]"):
                break
        self.need("]")
        return made

    def arguments(self, end: str, typed: bool) -> Any:
        """The parameters of a function or a lambda, up to what ends them."""
        before: list[Any] = []
        plain: list[Any] = []
        only: list[Any] = []
        only_defaults: list[Any] = []
        defaults: list[Any] = []
        rest: Any = None
        named: Any = None
        star = False
        while not self.op(end):
            if self.take("/"):
                if before or star or not plain:
                    raise self.wrong("at least one argument must precede /" if not plain and not before and not star else "/ must be ahead of *" if star else "/ may appear only once")
                before = plain
                plain = []
            elif self.take("**"):
                named = self.parameter(typed, False)
                if self.op("="):
                    raise self.wrong("var-keyword argument cannot have default value")
                self.take(",")
                if not self.op(end):
                    raise self.wrong("arguments cannot follow var-keyword argument")
                break
            elif self.take("*"):
                if star:
                    raise self.wrong("* argument may appear only once")
                star = True
                if self.op(","):
                    self.step()
                    if self.op(end) or self.op("**"):
                        raise self.wrong("named arguments must follow bare *")
                    continue
                if self.op(end):
                    raise self.wrong("named arguments must follow bare *")
                rest = self.parameter(typed, True)
                if self.op("="):
                    raise self.wrong("var-positional argument cannot have default value")
            else:
                one = self.parameter(typed, False)
                value: Any = self.expression() if self.take("=") else None
                if star:
                    only.append(one)
                    only_defaults.append(value)
                else:
                    plain.append(one)
                    if value is not None:
                        defaults.append(value)
                    elif defaults:
                        raise self.wrong("parameter without a default follows parameter with a default")
            if not self.take(","):
                break
        return arguments(before, plain, rest, only, only_defaults, named, defaults)

    def parameter(self, typed: bool, star: bool) -> Any:
        start = self.now
        name = self.name()
        kind: Any = None
        if typed and self.take(":"):
            first = self.now
            if star and self.take("*"):
                kind = self.put(Starred(self.bits(1), Load()), first)
            else:
                kind = self.expression()
        return self.put(arg(name, kind, None), start)

    def simple_line(self, body: list[Any]) -> None:
        while True:
            body.append(self.simple())
            if not self.take(";") or self.now.kind == "newline":
                break
        self.line_end()

    def simple(self) -> Any:
        start = self.now
        if start.kind == "keyword":
            word = start.text
            if word == "pass":
                self.step()
                return self.put(Pass(), start)
            if word == "break":
                self.step()
                return self.put(Break(), start)
            if word == "continue":
                self.step()
                return self.put(Continue(), start)
            if word == "return":
                self.step()
                value = None if self.ended() else self.star_expressions()
                return self.put(Return(value), start)
            if word == "raise":
                return self.raised()
            if word == "global" or word == "nonlocal":
                self.step()
                names = [self.name()]
                while self.take(","):
                    names.append(self.name())
                return self.put(Global(names) if word == "global" else Nonlocal(names), start)
            if word == "del":
                return self.deleted()
            if word == "assert":
                self.step()
                test = self.expression()
                message = self.expression() if self.take(",") else None
                return self.put(Assert(test, message), start)
            if word == "import":
                self.step()
                names_in = [self.imported()]
                while self.take(","):
                    names_in.append(self.imported())
                return self.put(Import(names_in), start)
            if word == "from":
                return self.import_from()
        elif start.kind == "name" and start.text == "type" and self.after().kind == "name":
            self.step()
            first = self.now
            name = self.put(Name(self.name(), Store()), first)
            kinds = self.type_params()
            self.need("=")
            return self.put(TypeAlias(name, kinds, self.expression()), start)
        return self.assignment(start)

    def ended(self) -> bool:
        return self.now.kind == "newline" or self.op(";")

    def raised(self) -> Any:
        start = self.step()
        if self.ended():
            return self.put(Raise(None, None), start)
        what = self.expression()
        cause = self.expression() if self.take("from") else None
        return self.put(Raise(what, cause), start)

    def deleted(self) -> Any:
        start = self.step()
        targets = [self.stored(self.bits(1), Del(), "delete")]
        while self.take(","):
            if self.ended():
                break
            targets.append(self.stored(self.bits(1), Del(), "delete"))
        return self.put(Delete(targets), start)

    def dotted(self) -> str:
        name = self.name()
        while self.take("."):
            name += "." + self.name()
        return name

    def imported(self) -> Any:
        start = self.now
        name = self.dotted()
        other: Optional[str] = self.name() if self.take("as") else None
        return self.put(alias(name, other), start)

    def import_from(self) -> Any:
        start = self.step()
        level = 0
        while self.op(".") or self.op("..."):
            level += len(self.step().text)
        module: Optional[str] = None if self.word("import") and level else self.dotted()
        self.need("import")
        names: list[Any] = []
        first = self.now
        if self.take("*"):
            names.append(self.put(alias("*", None), first))
            return self.put(ImportFrom(module, names, level), start)
        group = self.take("(")
        while True:
            one = self.now
            name = self.name()
            other: Optional[str] = self.name() if self.take("as") else None
            names.append(self.put(alias(name, other), one))
            if not self.take(","):
                break
            if group and self.op(")"):
                break
            if not group and self.ended():
                raise self.wrong("trailing comma not allowed without surrounding parentheses")
        if group:
            self.need(")")
        return self.put(ImportFrom(module, names, level), start)

    def assignment(self, start: _Token) -> Any:
        first = self.yielded() if self.word("yield") else self.star_expressions()
        if self.op(":"):
            return self.annotated(first, start)
        if self.now.kind == "op" and self.now.text[-1] == "=" and self.now.text not in ("=", "==", "<=", ">=", "!=", ":="):
            if not isinstance(first, (Name, Attribute, Subscript)):
                raise self.wrong(f"'{_described(first)}' is an illegal expression for augmented assignment")
            word = self.step().text
            value = self.yielded() if self.word("yield") else self.star_expressions()
            return self.put(AugAssign(self.stored(first, Store(), "assign to"), _operator(word[:-1]), value), start)
        if not self.op("="):
            if not self.ended():
                raise self.wrong("invalid syntax")
            return self.put(Expr(first), start)
        targets: list[Any] = []
        value = first
        while self.take("="):
            targets.append(self.stored(value, Store(), "assign to"))
            value = self.yielded() if self.word("yield") else self.star_expressions()
        return self.put(Assign(targets, value, None), start)

    def annotated(self, target: Any, start: _Token) -> Any:
        if isinstance(target, (List, Tuple)):
            raise self.wrong("only single target (not " + ("list" if isinstance(target, List) else "tuple") + ") can be annotated")
        if not isinstance(target, (Name, Attribute, Subscript)):
            raise self.wrong("illegal target for annotation")
        self.need(":")
        simple = 1 if isinstance(target, Name) and not (start.kind == "op") else 0
        kind = self.expression()
        value: Any = None
        if self.take("="):
            value = self.yielded() if self.word("yield") else self.star_expressions()
        return self.put(AnnAssign(self.stored(target, Store(), "assign to"), kind, value, simple), start)

    def stored(self, node: Any, use: Any, what: str) -> Any:
        """Turn an expression that was read into a target."""
        if isinstance(node, Name):
            node.ctx = use
        elif isinstance(node, Attribute):
            node.ctx = use
        elif isinstance(node, Subscript):
            node.ctx = use
        elif isinstance(node, Starred) and isinstance(use, Store):
            node.ctx = use
            self.stored(node.value, use, what)
        elif isinstance(node, Tuple):
            node.ctx = use
            for one in node.elts:
                self.stored(one, use, what)
        elif isinstance(node, List):
            node.ctx = use
            for one in node.elts:
                self.stored(one, use, what)
        else:
            raise self.wrong(f"cannot {what} {_described(node)}")
        return node

    def target(self) -> Any:
        """One target of `with ... as`."""
        start = self.now
        if self.take("*"):
            return self.stored(self.put(Starred(self.bits(1), Load()), start), Store(), "assign to")
        return self.stored(self.primary(), Store(), "assign to")

    def targets(self) -> Any:
        """The targets of a loop, up to its `in`."""
        start = self.now
        found: list[Any] = []
        comma = False
        while True:
            first = self.now
            if self.take("*"):
                found.append(self.put(Starred(self.bits(1), Load()), first))
            else:
                found.append(self.bits(1))
            comma = self.take(",")
            if not comma or self.word("in"):
                break
        if len(found) == 1 and not comma:
            return self.stored(found[0], Store(), "assign to")
        return self.stored(self.put(Tuple(found, Load()), start), Store(), "assign to")

    # ---- match ----

    def match(self) -> Any:
        """A `match` statement, or None where the word is only a name."""
        start = self.step()
        try:
            subject = self.match_subject()
            if not self.op(":") or self.after().kind != "newline":
                return None
            self.step()
            self.step()
        except SyntaxError:
            return None
        if self.now.kind != "indent" or not (self.after().kind == "name" and self.after().text == "case"):
            return None
        self.step()
        cases: list[Any] = []
        while self.now.kind != "dedent":
            if not (self.now.kind == "name" and self.now.text == "case"):
                raise self.wrong("invalid syntax")
            self.step()
            found = self.open_pattern()
            guard = self.named() if self.take("if") else None
            cases.append(match_case(found, guard, self.block("'case' statement")))
        self.step()
        return self.put(Match(subject, cases), start)

    def match_subject(self) -> Any:
        start = self.now
        first = self.star_named()
        if not self.op(","):
            if isinstance(first, Starred):
                raise self.wrong("invalid syntax")
            return first
        items = [first]
        while self.take(","):
            if self.op(":"):
                break
            items.append(self.star_named())
        return self.put(Tuple(items, Load()), start)

    def open_pattern(self) -> Any:
        start = self.now
        first = self.maybe_star_pattern()
        if not self.op(","):
            if isinstance(first, MatchStar):
                raise self.wrong("invalid syntax")
            return first
        found = [first]
        while self.take(","):
            if self.op(":") or self.word("if"):
                break
            found.append(self.maybe_star_pattern())
        return self.put(MatchSequence(found), start)

    def maybe_star_pattern(self) -> Any:
        start = self.now
        if self.take("*"):
            name = self.name()
            return self.put(MatchStar(None if name == "_" else name), start)
        return self.as_pattern()

    def as_pattern(self) -> Any:
        start = self.now
        options = [self.closed_pattern()]
        while self.take("|"):
            options.append(self.closed_pattern())
        found = options[0] if len(options) == 1 else self.put(MatchOr(options), start)
        if self.take("as"):
            name = self.name()
            if name == "_":
                raise self.wrong("cannot use '_' as a target")
            return self.put(MatchAs(found, name), start)
        return found

    def closed_pattern(self) -> Any:
        start = self.now
        if start.kind in ("number", "string", "fstart") or self.op("-"):
            value = self.pattern_value()
            return self.put(MatchValue(value), start)
        if start.kind == "keyword" and start.text in ("None", "True", "False"):
            self.step()
            return self.put(MatchSingleton(None if start.text == "None" else start.text == "True"), start)
        if start.kind == "name":
            return self.name_pattern(start)
        if self.op("(") or self.op("["):
            return self.group_pattern(start)
        if self.take("{"):
            return self.mapping_pattern(start)
        raise self.wrong("invalid syntax")

    def pattern_value(self) -> Any:
        """A number, maybe with a sign, or strings."""
        start = self.now
        if self.take("-"):
            if self.now.kind != "number":
                raise self.wrong("invalid syntax")
            return self.put(UnaryOp(USub(), self.atom()), start)
        if start.kind == "fstart":
            raise self.wrong("patterns may only match literals and attribute lookups")
        return self.atom()

    def name_pattern(self, start: _Token) -> Any:
        name = self.name()
        if not self.op(".") and not self.op("("):
            return self.put(MatchAs(None, None if name == "_" else name), start)
        value = self.put(Name(name, Load()), start)
        while self.take("."):
            value = self.put(Attribute(value, self.name(), Load()), start)
        if not self.take("("):
            return self.put(MatchValue(value), start)
        plain: list[Any] = []
        names: list[str] = []
        named: list[Any] = []
        while not self.op(")"):
            if self.now.kind == "name" and self.after().kind == "op" and self.after().text == "=":
                names.append(self.name())
                self.step()
                named.append(self.as_pattern())
            elif names:
                raise self.wrong("positional patterns follow keyword patterns")
            else:
                plain.append(self.as_pattern())
            if not self.take(","):
                break
        self.need(")")
        return self.put(MatchClass(value, plain, names, named), start)

    def group_pattern(self, start: _Token) -> Any:
        end = ")" if self.step().text == "(" else "]"
        found: list[Any] = []
        comma = False
        while not self.op(end):
            found.append(self.maybe_star_pattern())
            comma = self.take(",")
            if not comma:
                break
        self.need(end)
        if end == ")" and len(found) == 1 and not comma:
            if isinstance(found[0], MatchStar):
                raise self.wrong("invalid syntax")
            return found[0]
        return self.put(MatchSequence(found), start)

    def mapping_pattern(self, start: _Token) -> Any:
        keys: list[Any] = []
        values: list[Any] = []
        rest: Optional[str] = None
        while not self.op("}"):
            if rest is not None:
                raise self.wrong("invalid syntax")
            if self.take("**"):
                rest = self.name()
            else:
                keys.append(self.mapping_key())
                self.need(":")
                values.append(self.as_pattern())
            if not self.take(","):
                break
        self.need("}")
        return self.put(MatchMapping(keys, values, rest), start)

    def mapping_key(self) -> Any:
        start = self.now
        if start.kind == "keyword" and start.text in ("None", "True", "False"):
            return self.atom()
        if start.kind != "name":
            return self.pattern_value()
        value = self.put(Name(self.name(), Load()), start)
        if not self.op("."):
            raise self.wrong("invalid syntax")
        while self.take("."):
            value = self.put(Attribute(value, self.name(), Load()), start)
        return value

    # ---- expressions ----

    def begins(self) -> bool:
        """Whether an expression can begin with the next token."""
        now = self.now
        if now.kind == "keyword":
            return now.text in ("None", "True", "False", "not", "lambda", "await", "yield")
        if now.kind == "op":
            return now.text in ("(", "[", "{", "-", "+", "~", "...", "*")
        return now.kind in ("name", "number", "string", "fstart")

    def expressions(self) -> Any:
        """One or more with commas between, without stars."""
        start = self.now
        first = self.expression()
        if not self.op(","):
            return first
        items = [first]
        while self.take(","):
            if not self.begins():
                break
            items.append(self.expression())
        return self.put(Tuple(items, Load()), start)

    def star_expressions(self) -> Any:
        start = self.now
        first = self.star_expression()
        if not self.op(","):
            return first
        items = [first]
        while self.take(","):
            if not self.begins():
                break
            items.append(self.star_expression())
        return self.put(Tuple(items, Load()), start)

    def star_expression(self) -> Any:
        start = self.now
        if self.take("*"):
            return self.put(Starred(self.bits(1), Load()), start)
        return self.expression()

    def star_named(self) -> Any:
        start = self.now
        if self.take("*"):
            return self.put(Starred(self.bits(1), Load()), start)
        return self.named()

    def named(self) -> Any:
        """An expression, or `name := expression`."""
        start = self.now
        if start.kind == "name" and self.after().kind == "op" and self.after().text == ":=":
            target = self.put(Name(self.name(), Store()), start)
            self.step()
            return self.put(NamedExpr(target, self.expression()), start)
        return self.expression()

    def yielded(self) -> Any:
        start = self.step()
        if self.take("from"):
            return self.put(YieldFrom(self.expression()), start)
        value = self.star_expressions() if self.begins() else None
        return self.put(Yield(value), start)

    def expression(self) -> Any:
        start = self.now
        if self.take("lambda"):
            given = self.arguments(":", False)
            self.need(":")
            return self.put(Lambda(given, self.expression()), start)
        value = self.either()
        if not self.take("if"):
            return value
        test = self.either()
        if not self.take("else"):
            raise self.wrong("expected 'else' after 'if' expression")
        return self.put(IfExp(test, value, self.expression()), start)

    def either(self) -> Any:
        start = self.now
        first = self.both()
        if not self.word("or"):
            return first
        values = [first]
        while self.take("or"):
            values.append(self.both())
        return self.put(BoolOp(Or(), values), start)

    def both(self) -> Any:
        start = self.now
        first = self.inverted()
        if not self.word("and"):
            return first
        values = [first]
        while self.take("and"):
            values.append(self.inverted())
        return self.put(BoolOp(And(), values), start)

    def inverted(self) -> Any:
        start = self.now
        if self.take("not"):
            return self.put(UnaryOp(Not(), self.inverted()), start)
        return self.comparison()

    def comparison(self) -> Any:
        start = self.now
        left = self.bits(1)
        found = self.compared()
        if found is None:
            return left
        ops: list[Any] = []
        others: list[Any] = []
        while found is not None:
            ops.append(found)
            others.append(self.bits(1))
            found = self.compared()
        return self.put(Compare(left, ops, others), start)

    def compared(self) -> Any:
        """The comparison that comes next, if one does."""
        now = self.now
        if now.kind == "keyword":
            if now.text == "in":
                self.step()
                return In()
            if now.text == "is":
                self.step()
                return IsNot() if self.take("not") else Is()
            if now.text == "not" and self.after().kind == "keyword" and self.after().text == "in":
                self.step()
                self.step()
                return NotIn()
            return None
        if now.kind != "op":
            return None
        made: Any = None
        if now.text == "==":
            made = Eq()
        elif now.text == "!=":
            made = NotEq()
        elif now.text == "<":
            made = Lt()
        elif now.text == "<=":
            made = LtE()
        elif now.text == ">":
            made = Gt()
        elif now.text == ">=":
            made = GtE()
        if made is not None:
            self.step()
        return made

    def bits(self, least: int) -> Any:
        """The operators from `|` to `*`, those that bind at least this much."""
        start = self.now
        left = self.factor()
        while self.now.kind == "op":
            strength = _STRENGTH.get(self.now.text, 0)
            if strength < least:
                break
            how = _operator(self.step().text)
            left = self.put(BinOp(left, how, self.bits(strength + 1)), start)
        return left

    def factor(self) -> Any:
        start = self.now
        if start.kind == "op":
            if self.take("-"):
                return self.put(UnaryOp(USub(), self.factor()), start)
            if self.take("+"):
                return self.put(UnaryOp(UAdd(), self.factor()), start)
            if self.take("~"):
                return self.put(UnaryOp(Invert(), self.factor()), start)
        if self.take("await"):
            base = self.put(Await(self.primary()), start)
        else:
            base = self.primary()
        if self.take("**"):
            return self.put(BinOp(base, Pow(), self.factor()), start)
        return base

    def primary(self) -> Any:
        start = self.now
        value = self.atom()
        while self.now.kind == "op":
            if self.take("."):
                value = self.put(Attribute(value, self.name(), Load()), start)
            elif self.take("("):
                given: list[Any] = []
                keywords: list[Any] = []
                self.call_arguments(given, keywords)
                value = self.put(Call(value, given, keywords), start)
            elif self.take("["):
                index = self.slices()
                self.need("]")
                value = self.put(Subscript(value, index, Load()), start)
            else:
                break
        return value

    def call_arguments(self, given: list[Any], keywords: list[Any]) -> None:
        """What is between the brackets of a call, and the closing one."""
        opened = self.tokens[self.at - 1]
        spread = False
        while not self.op(")"):
            start = self.now
            if self.take("**"):
                spread = True
                keywords.append(self.put(keyword(None, self.expression()), start))
            elif self.take("*"):
                if spread:
                    raise self.wrong("iterable argument unpacking follows keyword argument unpacking")
                given.append(self.put(Starred(self.expression(), Load()), start))
            elif start.kind == "name" and self.after().kind == "op" and self.after().text == "=":
                name = self.name()
                self.step()
                keywords.append(self.put(keyword(name, self.expression()), start))
                if self.word("for") or self.word("async"):
                    raise self.wrong("invalid syntax. Maybe you meant '==' or ':=' instead of '='?")
            else:
                value = self.named()
                if self.word("for") or self.word("async"):
                    clauses = self.clauses()
                    if given or keywords or not self.op(")"):
                        raise self.wrong("Generator expression must be parenthesized")
                    self.step()
                    given.append(self.put(GeneratorExp(value, clauses), opened))
                    return
                if spread:
                    raise self.wrong("positional argument follows keyword argument unpacking")
                if [one for one in keywords if one.arg is not None]:
                    raise self.wrong("positional argument follows keyword argument")
                given.append(value)
            if not self.take(","):
                break
        if not self.op(")"):
            raise self.wrong("invalid syntax. Perhaps you forgot a comma?" if self.begins() else "invalid syntax")
        self.step()

    def slices(self) -> Any:
        start = self.now
        first = self.slice()
        if not self.op(",") and not isinstance(first, Starred):
            return first
        items = [first]
        while self.take(","):
            if self.op("]"):
                break
            items.append(self.slice())
        return self.put(Tuple(items, Load()), start)

    def slice(self) -> Any:
        start = self.now
        if self.op("*"):
            return self.star_named()
        low: Any = None
        if not self.op(":"):
            low = self.named()
            if not self.op(":"):
                return low
            if isinstance(low, NamedExpr) and start.kind == "name":
                raise self.wrong("invalid syntax")
        self.need(":")
        high: Any = None
        step: Any = None
        if not (self.op(":") or self.op("]") or self.op(",")):
            high = self.expression()
        if self.take(":") and not (self.op("]") or self.op(",")):
            step = self.expression()
        return self.put(Slice(low, high, step), start)

    def clauses(self) -> list[Any]:
        made: list[Any] = []
        while self.word("for") or self.word("async"):
            later = 1 if self.take("async") else 0
            self.need("for")
            target = self.targets()
            self.need("in")
            items = self.either()
            tests: list[Any] = []
            while self.take("if"):
                tests.append(self.either())
            made.append(comprehension(target, items, tests, later))
        return made

    def atom(self) -> Any:
        start = self.now
        if start.kind == "name":
            self.step()
            return self.put(Name(start.text, Load()), start)
        if start.kind == "number":
            self.step()
            return self.put(Constant(_number(start.text)), start)
        if start.kind in ("string", "fstart"):
            return self.strings()
        if start.kind == "keyword" and start.text in ("None", "True", "False"):
            self.step()
            return self.put(Constant(None if start.text == "None" else start.text == "True"), start)
        if self.take("..."):
            return self.put(Constant(ellipsis()), start)
        if self.take("("):
            return self.group(start)
        if self.take("["):
            return self.listed(start)
        if self.take("{"):
            return self.braces(start)
        raise self.wrong("invalid syntax")

    def group(self, start: _Token) -> Any:
        if self.take(")"):
            return self.put(Tuple([], Load()), start)
        if self.word("yield"):
            value = self.yielded()
            self.need(")")
            return value
        first = self.star_named()
        if self.word("for") or self.word("async"):
            if isinstance(first, Starred):
                raise self.wrong("iterable unpacking cannot be used in comprehension")
            clauses = self.clauses()
            self.need(")")
            return self.put(GeneratorExp(first, clauses), start)
        if self.take(")"):
            if isinstance(first, Starred):
                raise self.wrong("cannot use starred expression here")
            return first
        items = [first]
        self.more(items, ")")
        return self.put(Tuple(items, Load()), start)

    def more(self, items: list[Any], end: str) -> None:
        """The rest of what is listed, and the closing bracket."""
        while self.take(","):
            if self.op(end):
                break
            items.append(self.star_named())
        if not self.op(end):
            raise self.wrong("invalid syntax. Perhaps you forgot a comma?" if self.begins() else "invalid syntax")
        self.step()

    def listed(self, start: _Token) -> Any:
        if self.take("]"):
            return self.put(List([], Load()), start)
        first = self.star_named()
        if self.word("for") or self.word("async"):
            if isinstance(first, Starred):
                raise self.wrong("iterable unpacking cannot be used in comprehension")
            clauses = self.clauses()
            self.need("]")
            return self.put(ListComp(first, clauses), start)
        items = [first]
        self.more(items, "]")
        return self.put(List(items, Load()), start)

    def braces(self, start: _Token) -> Any:
        if self.take("}"):
            return self.put(Dict([], []), start)
        keys: list[Any] = []
        values: list[Any] = []
        if not self.op("**"):
            opening = self.now
            first = self.star_named()
            if isinstance(first, Starred) or not self.op(":"):
                if self.word("for") or self.word("async"):
                    if isinstance(first, Starred):
                        raise self.wrong("iterable unpacking cannot be used in comprehension")
                    clauses = self.clauses()
                    self.need("}")
                    return self.put(SetComp(first, clauses), start)
                items = [first]
                self.more(items, "}")
                return self.put(Set(items), start)
            if isinstance(first, NamedExpr) and opening.kind == "name":
                raise self.wrong("invalid syntax")
            self.step()
            value = self.expression()
            if self.word("for") or self.word("async"):
                clauses = self.clauses()
                self.need("}")
                return self.put(DictComp(first, value, clauses), start)
            keys.append(first)
            values.append(value)
            if not self.take(",") and not self.op("}"):
                raise self.wrong("invalid syntax. Perhaps you forgot a comma?" if self.begins() else "invalid syntax")
        while not self.op("}"):
            if self.take("**"):
                keys.append(None)
                values.append(self.bits(1))
            else:
                keys.append(self.expression())
                self.need(":")
                values.append(self.expression())
            if not self.take(","):
                break
        if not self.op("}"):
            raise self.wrong("invalid syntax. Perhaps you forgot a comma?" if self.begins() else "invalid syntax")
        self.step()
        return self.put(Dict(keys, values), start)

    # ---- strings ----

    def strings(self) -> Any:
        """Strings written one after the other are one."""
        start = self.now
        parts: list[Any] = []
        formatted = False
        binary = 0
        count = 0
        while self.now.kind in ("string", "fstart"):
            first = self.now
            count += 1
            if first.kind == "fstart":
                formatted = True
                self.step()
                self.formatted("r" in first.text, parts, "fend")
                self.step()
                continue
            self.step()
            prefix = first.text[: first.text.index("'") if "'" in first.text[:3] else first.text.index('"')].lower()
            if first.text[:3].count('"') and "'" in first.text[:3] and first.text[:3].index('"') < first.text[:3].index("'"):
                prefix = first.text[: first.text.index('"')].lower()
            size = 3 if first.text[len(prefix) : len(prefix) + 3] in ("'''", '"""') and len(first.text) >= len(prefix) + 6 else 1
            text = first.text[len(prefix) + size : -size]
            if "b" in prefix:
                binary += 1
                if not text.isascii():
                    raise _wrong("bytes can only contain ASCII literal characters", first.line)
            if "r" not in prefix:
                text = _unescaped(text, "b" in prefix, first.line)
            value: Any = text.encode("latin-1") if "b" in prefix else text
            parts.append(self.put(Constant(value, "u" if prefix == "u" else None), first))
        if binary and binary != count:
            raise _wrong("cannot mix bytes and nonbytes literals", start.line)
        if binary:
            return self.put(Constant(b"".join([one.value for one in parts])), start)
        if not formatted:
            return self.put(Constant("".join([one.value for one in parts]), parts[0].kind), start)
        return self.put(JoinedStr(_merged(parts)), start)

    def formatted(self, raw: bool, parts: list[Any], end: str) -> None:
        """The pieces of an f-string, or of a format in one, up to its end."""
        while self.now.kind != end and not (end == "}" and self.op("}")):
            start = self.now
            if start.kind == "ftext":
                self.step()
                text = start.text if raw else _unescaped(start.text, False, start.line)
                parts.append(self.put(Constant(text), start))
            elif self.take("{"):
                self.field(raw, parts, start)
            else:
                raise self.wrong("f-string: expecting '}'")

    def field(self, raw: bool, parts: list[Any], start: _Token) -> None:
        if self.op("}") or self.op("!") or self.op(":") or self.op("="):
            raise self.wrong(f"f-string: valid expression required before '{self.now.text}'")
        value = self.yielded() if self.word("yield") else self.star_expressions()
        shown: Optional[str] = None
        between = start
        if self.op("="):
            self.step()
            shown = self.source(start, self.now)
            between = _Token("ftext", "", start.end_line, start.end_col, self.now.line, self.now.col)
        how = -1
        if self.take("!"):
            if self.now.kind != "name" or self.now.text not in ("s", "r", "a"):
                raise self.wrong("f-string: invalid conversion character")
            how = ord(self.step().text)
        spec: Any = None
        first = self.now
        if self.take(":"):
            pieces: list[Any] = []
            self.formatted(raw, pieces, "}")
            spec = self.put(JoinedStr(_merged(pieces)), first)
        if not self.take("}"):
            raise self.wrong("f-string: expecting '}'")
        if shown is not None:
            if how < 0 and spec is None:
                how = ord("r")
            text: Any = self.put(Constant(shown), start)
            text.col_offset = between.col
            text.end_lineno = between.end_line
            text.end_col_offset = between.end_col
            parts.append(text)
        parts.append(self.put(FormattedValue(value, how, spec), start))

    def source(self, start: _Token, end: _Token) -> str:
        """The source after one token and before another."""
        rows = self.lines.lines[start.end_line - 1 : end.line]
        rows[-1] = rows[-1].encode("utf-8")[: end.col].decode("utf-8")
        rows[0] = rows[0].encode("utf-8")[start.end_col :].decode("utf-8")
        return "".join(rows)


_STRENGTH = {"|": 1, "^": 2, "&": 3, "<<": 4, ">>": 4, "+": 5, "-": 5, "*": 6, "/": 6, "//": 6, "%": 6, "@": 6}


def _merged(parts: list[Any]) -> list[Any]:
    """Text next to text becomes one piece, and empty text goes."""
    made: list[Any] = []
    for one in parts:
        if isinstance(one, Constant):
            if made and isinstance(made[-1], Constant):
                last: Constant = made[-1]
                last.value = last.value + one.value
                last.end_lineno = one.end_lineno
                last.end_col_offset = one.end_col_offset
                continue
        made.append(one)
    return [one for one in made if not (isinstance(one, Constant) and one.value == "")]


def _described(node: Any) -> str:
    """What an error calls an expression that cannot be assigned to."""
    if isinstance(node, Constant):
        if node.value is None or node.value is True or node.value is False:
            return str(node.value)
        return "ellipsis" if isinstance(node.value, ellipsis) else "literal"
    if isinstance(node, Call):
        return "function call"
    if isinstance(node, Compare):
        return "comparison"
    if isinstance(node, (Tuple, List, Name, Attribute, Subscript, Starred, Lambda)):
        return type(node).__name__.lower()
    if isinstance(node, IfExp):
        return "conditional expression"
    if isinstance(node, (JoinedStr, FormattedValue)):
        return "f-string expression"
    if isinstance(node, GeneratorExp):
        return "generator expression"
    if isinstance(node, (Yield, YieldFrom)):
        return "yield expression"
    if isinstance(node, Await):
        return "await expression"
    if isinstance(node, ListComp):
        return "list comprehension"
    if isinstance(node, SetComp):
        return "set comprehension"
    if isinstance(node, DictComp):
        return "dict comprehension"
    if isinstance(node, Dict):
        return "dict literal"
    if isinstance(node, Set):
        return "set display"
    if isinstance(node, NamedExpr):
        return "named expression"
    return "expression"


def parse(source: str, filename: str = "<unknown>", mode: str = "exec") -> Any:
    if filename != "<unknown>":
        __depyler_stop__("ast.parse: a file name is not supported")
    if mode == "eval":
        return _Parser(source).only_expression()
    if mode != "exec":
        __depyler_stop__(f"ast.parse: the mode {mode!r} is not supported")
    return _Parser(source).module()


def iter_fields(node: AST) -> Iterator[tuple[str, Any]]:
    for part in node._parts():
        yield part


def iter_child_nodes(node: AST) -> Iterator[Any]:
    for _, value in node._parts():
        if isinstance(value, AST):
            yield value
        elif isinstance(value, list):
            for one in value:
                if isinstance(one, AST):
                    yield one


def walk(node: AST) -> Iterator[Any]:
    todo: list[Any] = [node]
    at = 0
    while at < len(todo):
        one = todo[at]
        at += 1
        todo.extend(iter_child_nodes(one))
        yield one


def dump(node: AST, annotate_fields: bool = True, include_attributes: bool = False) -> str:
    return _dumped(node, annotate_fields, include_attributes)


def _dumped(node: Any, named: bool, placed: bool) -> str:
    if isinstance(node, list):
        return "[" + ", ".join([_dumped(one, named, placed) for one in node]) + "]"
    if not isinstance(node, AST):
        return repr(node)
    parts: list[str] = []
    for name, value in node._parts():
        if value is None and not isinstance(node, (Constant, MatchSingleton)):
            # what is left out has to be named from then on
            named = True
            continue
        if value is None and name == "kind":
            named = True
            continue
        text = _dumped(value, named, placed)
        parts.append(f"{name}={text}" if named else text)
    if placed and isinstance(node, _Placed):
        parts.append(f"lineno={node.lineno}, col_offset={node.col_offset}, end_lineno={node.end_lineno}, end_col_offset={node.end_col_offset}")
    return f"{type(node).__name__}({', '.join(parts)})"


def literal_eval(node_or_string: Any) -> Any:
    if isinstance(node_or_string, str):
        node_or_string = parse(node_or_string.lstrip(" \t"), mode="eval")
    if isinstance(node_or_string, Expression):
        node_or_string = node_or_string.body
    return _literal(node_or_string)


def _malformed(node: Any) -> ValueError:
    line = f" on line {node.lineno}" if isinstance(node, _Placed) else ""
    shown = f"<ast.{type(node).__name__} object at 0x{id(node):X}>" if isinstance(node, AST) else repr(node)
    return ValueError(f"malformed node or string{line}: {shown}")


def _literal(node: Any) -> Any:
    if isinstance(node, Constant):
        if isinstance(node.value, ellipsis):
            __depyler_stop__("ast.literal_eval: ... as a value is not supported")
        return node.value
    if isinstance(node, Tuple):
        return tuple([_literal(one) for one in node.elts])
    if isinstance(node, List):
        return [_literal(one) for one in node.elts]
    if isinstance(node, Set):
        return {_literal(one) for one in node.elts}
    if isinstance(node, Call):
        if isinstance(node.func, Name) and node.func.id == "set" and not node.args and not node.keywords:
            return set()
        raise _malformed(node)
    if isinstance(node, Dict):
        made: dict[Any, Any] = {}
        for key, value in zip(node.keys, node.values):
            made[_literal(key)] = _literal(value)
        return made
    if isinstance(node, UnaryOp) and isinstance(node.op, (UAdd, USub)):
        value = node.operand.value if isinstance(node.operand, Constant) else None
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise _malformed(node.operand)
        return -value if isinstance(node.op, USub) else +value
    raise _malformed(node)


def get_docstring(node: Any, clean: bool = True) -> Optional[str]:
    if not isinstance(node, (AsyncFunctionDef, FunctionDef, ClassDef, Module)):
        raise TypeError(f"{type(node).__name__!r} can't have docstrings")
    if not node.body or not isinstance(node.body[0], Expr):
        return None
    first = node.body[0].value
    if not isinstance(first, Constant) or not isinstance(first.value, str):
        return None
    text: str = first.value
    return _cleaned(text) if clean else text


def _cleaned(text: str) -> str:
    lines = text.expandtabs().split("\n")
    margin = -1
    for line in lines[1:]:
        if line.lstrip():
            depth = len(line) - len(line.lstrip())
            margin = depth if margin < 0 else min(margin, depth)
    lines[0] = lines[0].lstrip()
    if margin > 0:
        lines = lines[:1] + [line[margin:] for line in lines[1:]]
    while lines and not lines[-1]:
        lines.pop()
    while lines and not lines[0]:
        lines.pop(0)
    return "\n".join(lines)


# ---- a tree as source again ----

# how tightly each kind of expression binds
_NAMED, _TUPLE, _YIELD, _TEST, _OR, _AND, _NOT, _COMPARE, _BITS = 1, 2, 3, 4, 5, 6, 7, 8, 9
_FACTOR, _POWER, _AWAIT, _ATOM = 15, 16, 17, 18
_QUOTES = ["'", '"', '"""', "'''"]


def unparse(ast_obj: Any) -> str:
    if not isinstance(ast_obj, (expr, Expression)):
        __depyler_stop__(f"ast.unparse: only expressions are supported, not {type(ast_obj).__name__}")
    return _source(ast_obj.body if isinstance(ast_obj, Expression) else ast_obj, _TEST)


def _enclosed(text: str, own: int, around: int) -> str:
    return f"({text})" if around > own else text


def _all(nodes: list[Any]) -> str:
    return ", ".join([_source(one, _TEST) for one in nodes])


def _items(nodes: list[Any]) -> str:
    return _all(nodes) + ("," if len(nodes) == 1 else "")


def _source(node: Any, around: int) -> str:
    """An expression as source, in brackets if what is around it binds tighter."""
    if isinstance(node, Name):
        return node.id
    if isinstance(node, Constant):
        return _constant(node)
    if isinstance(node, Attribute):
        number = isinstance(node.value, Constant) and isinstance(node.value.value, int)
        return _source(node.value, _ATOM) + (" ." if number else ".") + node.attr
    if isinstance(node, Call):
        named = [(one.arg + "=" if one.arg is not None else "**") + _source(one.value, _TEST) for one in node.keywords]
        return _source(node.func, _ATOM) + "(" + ", ".join([_source(one, _TEST) for one in node.args] + named) + ")"
    if isinstance(node, Subscript):
        inner = _items(node.slice.elts) if isinstance(node.slice, Tuple) and node.slice.elts else _source(node.slice, _TEST)
        return f"{_source(node.value, _ATOM)}[{inner}]"
    if isinstance(node, (BinOp, UnaryOp, BoolOp, Compare)):
        return _operation(node, around)
    if isinstance(node, Tuple):
        return f"({_items(node.elts)})" if not node.elts or around > _TUPLE else _items(node.elts)
    if isinstance(node, List):
        return f"[{_all(node.elts)}]"
    if isinstance(node, Set):
        return "{" + _all(node.elts) + "}" if node.elts else "{*()}"
    if isinstance(node, Dict):
        pairs: list[str] = []
        for key, value in zip(node.keys, node.values):
            pairs.append("**" + _source(value, _BITS) if key is None else _source(key, _TEST) + ": " + _source(value, _TEST))
        return "{" + ", ".join(pairs) + "}"
    if isinstance(node, JoinedStr):
        return _formatted(node)
    if isinstance(node, FormattedValue):
        return _field(node)
    if isinstance(node, Starred):
        return "*" + _source(node.value, _BITS)
    if isinstance(node, Slice):
        text = (_source(node.lower, _TEST) if node.lower is not None else "") + ":"
        text += _source(node.upper, _TEST) if node.upper is not None else ""
        return text + (":" + _source(node.step, _TEST) if node.step is not None else "")
    return _less_common(node, around)


def _less_common(node: Any, around: int) -> str:
    if isinstance(node, IfExp):
        text = f"{_source(node.body, _TEST + 1)} if {_source(node.test, _TEST + 1)} else {_source(node.orelse, _TEST)}"
        return _enclosed(text, _TEST, around)
    if isinstance(node, Lambda):
        given = _given(node.args)
        return _enclosed("lambda" + (" " + given if given else "") + ": " + _source(node.body, _TEST), _TEST, around)
    if isinstance(node, ListComp):
        return "[" + _source(node.elt, _TEST) + _loops(node.generators) + "]"
    if isinstance(node, SetComp):
        return "{" + _source(node.elt, _TEST) + _loops(node.generators) + "}"
    if isinstance(node, GeneratorExp):
        return "(" + _source(node.elt, _TEST) + _loops(node.generators) + ")"
    if isinstance(node, DictComp):
        return "{" + _source(node.key, _TEST) + ": " + _source(node.value, _TEST) + _loops(node.generators) + "}"
    if isinstance(node, NamedExpr):
        return _enclosed(f"{_source(node.target, _ATOM)} := {_source(node.value, _ATOM)}", _NAMED, around)
    if isinstance(node, Await):
        return _enclosed("await " + _source(node.value, _ATOM), _AWAIT, around)
    if isinstance(node, YieldFrom):
        return _enclosed("yield from " + _source(node.value, _ATOM), _YIELD, around)
    if isinstance(node, Yield):
        return _enclosed("yield" + (" " + _source(node.value, _ATOM) if node.value is not None else ""), _YIELD, around)
    __depyler_stop__(f"ast.unparse: {type(node).__name__} is not supported")
    return ""


def _loops(clauses: list[Any]) -> str:
    text = ""
    for one in clauses:
        text += (" async for " if one.is_async else " for ") + _source(one.target, _TUPLE) + " in " + _source(one.iter, _TEST + 1)
        for test in one.ifs:
            text += " if " + _source(test, _TEST + 1)
    return text


def _one_given(one: Any, default: Any) -> str:
    kind = "" if one.annotation is None else ": " + _source(one.annotation, _TEST)
    return one.arg + kind + ("" if default is None else "=" + _source(default, _TEST))


def _given(given: Any) -> str:
    """The parameters of a lambda."""
    plain = given.posonlyargs + given.args
    bare = len(plain) - len(given.defaults)
    parts: list[str] = []
    for at, one in enumerate(plain):
        parts.append(_one_given(one, given.defaults[at - bare] if at >= bare else None))
        if at + 1 == len(given.posonlyargs):
            parts.append("/")
    if given.vararg is not None:
        parts.append("*" + _one_given(given.vararg, None))
    elif given.kwonlyargs:
        parts.append("*")
    for one, default in zip(given.kwonlyargs, given.kw_defaults):
        parts.append(_one_given(one, default))
    if given.kwarg is not None:
        parts.append("**" + _one_given(given.kwarg, None))
    return ", ".join(parts)


def _binary(how: Any) -> tuple[str, int]:
    if isinstance(how, Add):
        return ("+", 13)
    if isinstance(how, Sub):
        return ("-", 13)
    if isinstance(how, Mult):
        return ("*", 14)
    if isinstance(how, Div):
        return ("/", 14)
    if isinstance(how, FloorDiv):
        return ("//", 14)
    if isinstance(how, Mod):
        return ("%", 14)
    if isinstance(how, MatMult):
        return ("@", 14)
    if isinstance(how, Pow):
        return ("**", _POWER)
    if isinstance(how, LShift):
        return ("<<", 12)
    if isinstance(how, RShift):
        return (">>", 12)
    if isinstance(how, BitOr):
        return ("|", _BITS)
    if isinstance(how, BitXor):
        return ("^", 10)
    return ("&", 11)


def _comparing(how: Any) -> str:
    if isinstance(how, Eq):
        return "=="
    if isinstance(how, NotEq):
        return "!="
    if isinstance(how, Lt):
        return "<"
    if isinstance(how, LtE):
        return "<="
    if isinstance(how, Gt):
        return ">"
    if isinstance(how, GtE):
        return ">="
    if isinstance(how, Is):
        return "is"
    if isinstance(how, IsNot):
        return "is not"
    return "in" if isinstance(how, In) else "not in"


def _operation(node: Any, around: int) -> str:
    if isinstance(node, BinOp):
        sign, own = _binary(node.op)
        right = sign == "**"
        return _enclosed(f"{_source(node.left, own + 1 if right else own)} {sign} {_source(node.right, own if right else own + 1)}", own, around)
    if isinstance(node, UnaryOp):
        if isinstance(node.op, Not):
            return _enclosed("not " + _source(node.operand, _NOT), _NOT, around)
        sign = "-" if isinstance(node.op, USub) else "+" if isinstance(node.op, UAdd) else "~"
        return _enclosed(sign + _source(node.operand, _FACTOR), _FACTOR, around)
    if isinstance(node, Compare):
        text = _source(node.left, _COMPARE + 1)
        for how, other in zip(node.ops, node.comparators):
            text += f" {_comparing(how)} {_source(other, _COMPARE + 1)}"
        return _enclosed(text, _COMPARE, around)
    both = isinstance(node.op, And)
    own = _AND if both else _OR
    # each value is taken to bind tighter than the one before it
    values = [_source(one, min(own + 1 + at, _ATOM)) for at, one in enumerate(node.values)]
    return _enclosed((" and " if both else " or ").join(values), own, around)


def _constant(node: Constant) -> str:
    value = node.value
    if isinstance(value, ellipsis):
        return "..."
    text = repr(value)
    if isinstance(value, float):
        return text.replace("inf", "1e309").replace("nan", "(1e309-1e309)")
    return "u" + text if node.kind == "u" else text


def _field(node: FormattedValue) -> str:
    inner = _source(node.value, _TEST + 1)
    text = "{ " + inner if inner.startswith("{") else "{" + inner
    if node.conversion != -1:
        text += "!" + chr(node.conversion)
    if node.format_spec is not None:
        text += ":"
        for one in node.format_spec.values:
            if isinstance(one, FormattedValue):
                text += _field(one)
            else:
                plain: str = one.value
                plain = plain.replace("{", "{{").replace("}", "}}").replace("\\", "\\\\")
                text += plain.replace("'", "\\'").replace('"', '\\"').replace("\n", "\\n")
    return text + "}"


def _escaped(text: str) -> str:
    parts: list[str] = []
    for char in text:
        if char == "\\" or not char.isprintable():
            code = ord(char)
            named = {"\\": "\\\\", "\n": "\\n", "\r": "\\r", "\t": "\\t"}.get(char)
            parts.append(named if named is not None else f"\\x{code:02x}" if code < 256 else f"\\u{code:04x}" if code < 65536 else f"\\U{code:08x}")
        else:
            parts.append(char)
    return "".join(parts)


def _formatted(node: JoinedStr) -> str:
    """An f-string, in quotes that none of its pieces holds."""
    pieces: list[tuple[str, bool]] = []
    for one in node.values:
        if isinstance(one, Constant):
            pieces.append((str(one.value).replace("{", "{{").replace("}", "}}"), True))
        else:
            pieces.append((_field(one), False))
    quotes = list(_QUOTES)
    made: list[str] = []
    for text, plain in pieces:
        if not plain:
            if "\n" in text:
                quotes = [q for q in quotes if len(q) == 3]
            left = [q for q in quotes if q not in text]
            quotes = left if left else quotes
            made.append(text)
            continue
        shown = _escaped(text)
        left = [q for q in quotes if q not in shown]
        if not left:
            whole = repr(text)
            # the first quotes still allowed that are of the kind repr() took
            same = [q for q in quotes if whole[0] in q]
            if not same:
                return _in_any_case(pieces)
            quotes = same[:1]
            made.append(whole[1:-1])
            continue
        if shown:
            left = [q for q in left if q[0] != shown[-1]] + [q for q in left if q[0] == shown[-1]]
            if left[0][0] == shown[-1]:
                shown = shown[:-1] + "\\" + shown[-1]
        quotes = left
        made.append(shown)
    return f"f{quotes[0]}{''.join(made)}{quotes[0]}"


def _in_any_case(pieces: list[tuple[str, bool]]) -> str:
    """Where no quotes suit every piece."""
    made = [repr('"' + text)[2:-1] if plain else text for text, plain in pieces]
    return "f'''" + "".join(made) + "'''"
