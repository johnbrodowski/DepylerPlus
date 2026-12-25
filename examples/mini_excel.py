"""MiniExcel: A ~950-line, 100% untyped Multi-Sheet Reactive Spreadsheet Engine.

Exercises a completely different, brutal set of dynamic Python features:
- Regular expressions (`re.match`, `re.findall`) for cell/range parsing
- Reactive dependency DAG with BFS dirty propagation (`collections.deque`) and
  DFS 3-color cycle detection (`CircularRefError`)
- Formula lexer + recursive-descent parser with 16 built-in spreadsheet functions
  (`SUM`, `AVG`, `MIN`, `MAX`, `COUNT`, `IF`, `IFERROR`, `ROUND`, `ABS`, `LEN`,
  `UPPER`, `LOWER`, `CONCAT`, `VLOOKUP`, `MEDIAN`, `STDEV`)
- Cross-sheet references (`Pricing!B2`), ranges (`A1:C5`), and error values
  (`#DIV/0!`, `#CYCLE!`, `#REF!`, `#NAME!`, `#N/A`, `#VALUE!`)
- Command-pattern Undo / Redo stack with snapshots
- File I/O (`with open(...) as f:`) JSON workbook save/reload round-trip
- Multi-sheet financial modeling workload (3 sheets: Pricing, Sales, Summary)
"""

import json
import math
import os
import re
import tempfile
from collections import deque


# ============================================================================
# 1. EXCEPTIONS & ERROR VALUES
# ============================================================================

class SheetError(Exception):
    def __init__(self, code, detail=""):
        super().__init__(f"{code}: {detail}" if detail else code)
        self.code = code
        self.detail = detail


class FormulaParseError(SheetError):
    def __init__(self, detail):
        super().__init__("#PARSE!", detail)


class CircularRefError(SheetError):
    def __init__(self, path):
        super().__init__("#CYCLE!", " -> ".join(path))


class CellErrorVal:
    def __init__(self, code, detail=""):
        self.code = code
        self.detail = detail

    def __str__(self):
        return self.code


# ============================================================================
# 2. CELL ADDRESSING & RANGE EXPANSION (re)
# ============================================================================

def col_to_index(col_str):
    idx = 0
    for ch in col_str.upper():
        idx = idx * 26 + (ord(ch) - ord("A") + 1)
    return idx - 1


def index_to_col(idx):
    n = idx + 1
    chars = []
    while n > 0:
        rem = (n - 1) % 26
        chars.append(chr(ord("A") + rem))
        n = (n - 1) // 26
    chars.reverse()
    return "".join(chars)


def parse_cell_ref(ref_str, default_sheet):
    m = re.match(r"^(?:([A-Za-z_][A-Za-z0-9_]*)!)?\$?([A-Za-z]+)\$?(\d+)$", ref_str.strip())
    if m is None:
        raise SheetError("#REF!", f"Invalid cell ref '{ref_str}'")
    sheet = m.group(1) if m.group(1) is not None else default_sheet
    col = col_to_index(m.group(2))
    row = int(m.group(3)) - 1
    if row < 0 or col < 0:
        raise SheetError("#REF!", f"Out of bounds '{ref_str}'")
    return (sheet, col, row)


def format_coord(col, row):
    return f"{index_to_col(col)}{row + 1}"


def format_full_ref(sheet, col, row):
    return f"{sheet}!{format_coord(col, row)}"


def expand_range(sheet, start_col, start_row, end_col, end_row):
    c0 = min(start_col, end_col)
    c1 = max(start_col, end_col)
    r0 = min(start_row, end_row)
    r1 = max(start_row, end_row)
    for r in range(r0, r1 + 1):
        for c in range(c0, c1 + 1):
            yield (sheet, c, r)


# ============================================================================
# 3. FORMULA LEXER & AST
# ============================================================================

class Tok:
    def __init__(self, kind, val):
        self.kind = kind
        self.val = val


def lex_formula(src):
    tokens = []
    i = 0
    n = len(src)
    while i < n:
        ch = src[i]
        if ch in (" ", "\t"):
            i += 1
            continue
        if ch == '"':
            i += 1
            buf = []
            while i < n and src[i] != '"':
                if src[i] == "\\" and i + 1 < n:
                    buf.append(src[i + 1])
                    i += 2
                else:
                    buf.append(src[i])
                    i += 1
            if i >= n:
                raise FormulaParseError("Unterminated string")
            i += 1
            tokens.append(Tok("STR", "".join(buf)))
            continue
        if ch.isdigit() or (ch == "." and i + 1 < n and src[i + 1].isdigit()):
            buf = []
            has_dot = False
            while i < n and (src[i].isdigit() or (src[i] == "." and not has_dot)):
                if src[i] == ".":
                    has_dot = True
                buf.append(src[i])
                i += 1
            text = "".join(buf)
            tokens.append(Tok("NUM", float(text) if has_dot else int(text)))
            continue
        if ch.isalpha() or ch in ("_", "$"):
            buf = []
            while i < n and (src[i].isalnum() or ch == "_" or src[i] in ("_", "$", "!")):
                buf.append(src[i])
                i += 1
            word = "".join(buf)
            upper = word.upper()
            if upper == "TRUE":
                tokens.append(Tok("BOOL", True))
            elif upper == "FALSE":
                tokens.append(Tok("BOOL", False))
            else:
                tokens.append(Tok("IDENT", word))
            continue
        two = src[i:i + 2]
        if two in ("<>", "!=", "<=", ">=", "**"):
            tokens.append(Tok("OP", "!=" if two == "<>" else two))
            i += 2
            continue
        if ch in ("+", "-", "*", "/", "=", "<", ">", "&"):
            tokens.append(Tok("OP", ch))
            i += 1
            continue
        if ch in ("(", ")", ",", ":"):
            tokens.append(Tok("PUNCT", ch))
            i += 1
            continue
        raise FormulaParseError(f"Unexpected char '{ch}'")
    tokens.append(Tok("EOF", ""))
    return tokens


class FNode:
    pass


class NumNode(FNode):
    def __init__(self, val):
        self.val = val


class StrNode(FNode):
    def __init__(self, val):
        self.val = val


class BoolNode(FNode):
    def __init__(self, val):
        self.val = val


class RefNode(FNode):
    def __init__(self, sheet, col, row):
        self.sheet = sheet
        self.col = col
        self.row = row


class RangeNode(FNode):
    def __init__(self, sheet, c0, r0, c1, r1):
        self.sheet = sheet
        self.c0 = c0
        self.r0 = r0
        self.c1 = c1
        self.r1 = r1


class UnaryNode(FNode):
    def __init__(self, op, arg):
        self.op = op
        self.arg = arg


class BinNode(FNode):
    def __init__(self, op, left, right):
        self.op = op
        self.left = left
        self.right = right


class CallNode(FNode):
    def __init__(self, name, args):
        self.name = name.upper()
        self.args = args


class FormulaParser:
    def __init__(self, tokens, sheet_name):
        self.tokens = tokens
        self.pos = 0
        self.sheet_name = sheet_name

    def cur(self):
        return self.tokens[self.pos]

    def match_punct(self, p):
        if self.cur().kind == "PUNCT" and self.cur().val == p:
            self.pos += 1
            return True
        return False

    def expect_punct(self, p):
        if not self.match_punct(p):
            raise FormulaParseError(f"Expected '{p}', got '{self.cur().val}'")

    def parse(self):
        node = self.parse_cmp()
        if self.cur().kind != "EOF":
            raise FormulaParseError(f"Trailing token '{self.cur().val}'")
        return node

    def parse_cmp(self):
        left = self.parse_concat()
        while self.cur().kind == "OP" and self.cur().val in ("=", "!=", "<", "<=", ">", ">="):
            op = self.cur().val
            self.pos += 1
            left = BinNode(op, left, self.parse_concat())
        return left

    def parse_concat(self):
        left = self.parse_add()
        while self.cur().kind == "OP" and self.cur().val == "&":
            self.pos += 1
            left = BinNode("&", left, self.parse_add())
        return left

    def parse_add(self):
        left = self.parse_mul()
        while self.cur().kind == "OP" and self.cur().val in ("+", "-"):
            op = self.cur().val
            self.pos += 1
            left = BinNode(op, left, self.parse_mul())
        return left

    def parse_mul(self):
        left = self.parse_pow()
        while self.cur().kind == "OP" and self.cur().val in ("*", "/"):
            op = self.cur().val
            self.pos += 1
            left = BinNode(op, left, self.parse_pow())
        return left

    def parse_pow(self):
        left = self.parse_unary()
        if self.cur().kind == "OP" and self.cur().val == "**":
            self.pos += 1
            return BinNode("**", left, self.parse_pow())
        return left

    def parse_unary(self):
        if self.cur().kind == "OP" and self.cur().val in ("-", "+"):
            op = self.cur().val
            self.pos += 1
            return UnaryNode(op, self.parse_unary())
        return self.parse_primary()

    def parse_primary(self):
        tok = self.cur()
        if tok.kind == "NUM":
            self.pos += 1
            return NumNode(tok.val)
        if tok.kind == "STR":
            self.pos += 1
            return StrNode(tok.val)
        if tok.kind == "BOOL":
            self.pos += 1
            return BoolNode(tok.val)
        if tok.kind == "PUNCT" and tok.val == "(":
            self.pos += 1
            e = self.parse_cmp()
            self.expect_punct(")")
            return e
        if tok.kind == "IDENT":
            word = tok.val
            self.pos += 1
            if self.match_punct("("):
                args = []
                if not (self.cur().kind == "PUNCT" and self.cur().val == ")"):
                    args.append(self.parse_cmp())
                    while self.match_punct(","):
                        args.append(self.parse_cmp())
                self.expect_punct(")")
                return CallNode(word, args)
            s1, c1, r1 = parse_cell_ref(word, self.sheet_name)
            if self.match_punct(":"):
                if self.cur().kind != "IDENT":
                    raise FormulaParseError("Expected cell ref after ':'")
                word2 = self.cur().val
                self.pos += 1
                s2, c2, r2 = parse_cell_ref(word2, s1)
                if s2 != s1:
                    raise SheetError("#REF!", "Cross-sheet range not allowed")
                return RangeNode(s1, c1, r1, c2, r2)
            return RefNode(s1, c1, r1)
        raise FormulaParseError(f"Unexpected token {tok.kind} '{tok.val}'")


def collect_deps(node, out_set):
    if isinstance(node, RefNode):
        out_set.add((node.sheet, node.col, node.row))
    elif isinstance(node, RangeNode):
        for coord in expand_range(node.sheet, node.c0, node.r0, node.c1, node.r1):
            out_set.add(coord)
    elif isinstance(node, UnaryNode):
        collect_deps(node.arg, out_set)
    elif isinstance(node, BinNode):
        collect_deps(node.left, out_set)
        collect_deps(node.right, out_set)
    elif isinstance(node, CallNode):
        for a in node.args:
            collect_deps(a, out_set)


# ============================================================================
# 4. WORKSHEET, WORKBOOK, REACTIVE DAG & UNDO/REDO
# ============================================================================

class Cell:
    def __init__(self, raw, fmt=""):
        self.raw = raw
        self.fmt = fmt
        self.ast = None
        self.deps = set()
        self.value = None
        self.dirty = True


class Sheet:
    def __init__(self, name):
        self.name = name
        self.cells = {}

    def get_cell(self, col, row):
        return self.cells.get((col, row), None)

    def bounds(self):
        if not self.cells:
            return (0, 0)
        max_c = 0
        max_r = 0
        for c, r in self.cells.keys():
            if c > max_c:
                max_c = c
            if r > max_r:
                max_r = r
        return (max_c + 1, max_r + 1)


class EditCommand:
    def __init__(self, sheet, col, row, old_raw, old_fmt, new_raw, new_fmt):
        self.sheet = sheet
        self.col = col
        self.row = row
        self.old_raw = old_raw
        self.old_fmt = old_fmt
        self.new_raw = new_raw
        self.new_fmt = new_fmt


class Workbook:
    def __init__(self):
        self.sheets = {}
        self.dependents = {}
        self.undo_stack = []
        self.redo_stack = []
        self.eval_count = 0

    def add_sheet(self, name):
        if name not in self.sheets:
            self.sheets[name] = Sheet(name)
        return self.sheets[name]

    def set_cell(self, sheet_name, ref, raw, fmt="", record_undo=True):
        sheet = self.add_sheet(sheet_name)
        s_name, col, row = parse_cell_ref(ref, sheet_name)
        sheet = self.add_sheet(s_name)
        old = sheet.get_cell(col, row)
        old_raw = old.raw if old is not None else None
        old_fmt = old.fmt if old is not None else ""

        self._apply_cell(s_name, col, row, raw, fmt)
        if record_undo:
            self.undo_stack.append(EditCommand(s_name, col, row, old_raw, old_fmt, raw, fmt))
            self.redo_stack = []

    def _apply_cell(self, sheet_name, col, row, raw, fmt):
        sheet = self.add_sheet(sheet_name)
        key = (sheet_name, col, row)

        # Unregister old dependencies
        old = sheet.get_cell(col, row)
        if old is not None:
            for dep in old.deps:
                if dep in self.dependents:
                    self.dependents[dep].discard(key)

        if raw is None:
            if (col, row) in sheet.cells:
                del sheet.cells[(col, row)]
            self.mark_dirty_cascade(key)
            return

        cell = Cell(raw, fmt)
        if isinstance(raw, str) and raw.startswith("="):
            try:
                tokens = lex_formula(raw[1:])
                cell.ast = FormulaParser(tokens, sheet_name).parse()
                collect_deps(cell.ast, cell.deps)
            except SheetError as err:
                cell.value = CellErrorVal(err.code, err.detail)
                cell.dirty = False
        else:
            cell.value = raw
            cell.dirty = False

        sheet.cells[(col, row)] = cell
        for dep in cell.deps:
            if dep not in self.dependents:
                self.dependents[dep] = set()
            self.dependents[dep].add(key)

        self.mark_dirty_cascade(key)

    def mark_dirty_cascade(self, start_key):
        q = deque([start_key])
        visited = set([start_key])
        while q:
            cur = q.popleft()
            sname, c, r = cur
            if sname in self.sheets:
                cell = self.sheets[sname].get_cell(c, r)
                if cell is not None and cell.ast is not None:
                    cell.dirty = True
            for nxt in self.dependents.get(cur, set()):
                if nxt not in visited:
                    visited.add(nxt)
                    q.append(nxt)

    def undo(self):
        if not self.undo_stack:
            return False
        cmd = self.undo_stack.pop()
        self._apply_cell(cmd.sheet, cmd.col, cmd.row, cmd.old_raw, cmd.old_fmt)
        self.redo_stack.append(cmd)
        return True

    def redo(self):
        if not self.redo_stack:
            return False
        cmd = self.redo_stack.pop()
        self._apply_cell(cmd.sheet, cmd.col, cmd.row, cmd.new_raw, cmd.new_fmt)
        self.undo_stack.append(cmd)
        return True

    def get_value(self, sheet_name, col, row, stack=None):
        if sheet_name not in self.sheets:
            return CellErrorVal("#REF!", f"Unknown sheet {sheet_name}")
        cell = self.sheets[sheet_name].get_cell(col, row)
        if cell is None:
            return None
        if not cell.dirty:
            return cell.value

        key = (sheet_name, col, row)
        if stack is None:
            stack = []
        if key in stack:
            cycle = [format_full_ref(s, c, r) for s, c, r in stack] + [format_full_ref(sheet_name, col, row)]
            raise CircularRefError(cycle)

        stack.append(key)
        try:
            self.eval_count += 1
            val = self.eval_node(cell.ast, stack)
            cell.value = val
            cell.dirty = False
            return val
        except SheetError as err:
            cell.value = CellErrorVal(err.code, err.detail)
            cell.dirty = False
            return cell.value
        finally:
            stack.pop()

    def eval_all(self):
        for sname in sorted(self.sheets.keys()):
            sheet = self.sheets[sname]
            for c, r in sorted(sheet.cells.keys()):
                self.get_value(sname, c, r)

    def to_number(self, val):
        if isinstance(val, CellErrorVal):
            raise SheetError(val.code, val.detail)
        if val is None:
            return 0
        if isinstance(val, bool):
            return 1 if val else 0
        if isinstance(val, (int, float)):
            return val
        raise SheetError("#VALUE!", f"Expected number, got '{val}'")

    def collect_arg_values(self, args, stack):
        vals = []
        for a in args:
            if isinstance(a, RangeNode):
                for s, c, r in expand_range(a.sheet, a.c0, a.r0, a.c1, a.r1):
                    v = self.get_value(s, c, r, stack)
                    if isinstance(v, CellErrorVal):
                        raise SheetError(v.code, v.detail)
                    vals.append(v)
            else:
                v = self.eval_node(a, stack)
                if isinstance(v, CellErrorVal):
                    raise SheetError(v.code, v.detail)
                vals.append(v)
        return vals

    def eval_node(self, node, stack):
        if isinstance(node, NumNode):
            return node.val
        if isinstance(node, StrNode):
            return node.val
        if isinstance(node, BoolNode):
            return node.val
        if isinstance(node, RefNode):
            v = self.get_value(node.sheet, node.col, node.row, stack)
            if isinstance(v, CellErrorVal):
                raise SheetError(v.code, v.detail)
            return v
        if isinstance(node, UnaryNode):
            v = self.to_number(self.eval_node(node.arg, stack))
            return -v if node.op == "-" else v
        if isinstance(node, BinNode):
            lv = self.eval_node(node.left, stack)
            rv = self.eval_node(node.right, stack)
            if isinstance(lv, CellErrorVal):
                raise SheetError(lv.code, lv.detail)
            if isinstance(rv, CellErrorVal):
                raise SheetError(rv.code, rv.detail)
            if node.op == "&":
                ls = "" if lv is None else str(lv)
                rs = "" if rv is None else str(rv)
                return ls + rs
            if node.op in ("=", "!=", "<", "<=", ">", ">="):
                if node.op == "=":
                    return lv == rv
                if node.op == "!=":
                    return lv != rv
                if node.op == "<":
                    return lv < rv
                if node.op == "<=":
                    return lv <= rv
                if node.op == ">":
                    return lv > rv
                return lv >= rv
            ln = self.to_number(lv)
            rn = self.to_number(rv)
            if node.op == "+":
                return ln + rn
            if node.op == "-":
                return ln - rn
            if node.op == "*":
                return ln * rn
            if node.op == "/":
                if rn == 0:
                    raise SheetError("#DIV/0!", "Division by zero")
                return ln / rn
            if node.op == "**":
                return ln ** rn
            raise SheetError("#VALUE!", f"Unknown op {node.op}")
        if isinstance(node, CallNode):
            return self.eval_func(node.name, node.args, stack)
        raise SheetError("#VALUE!", "Unsupported AST node")

    def eval_func(self, name, args, stack):
        if name == "IF":
            if len(args) != 3:
                raise SheetError("#VALUE!", "IF takes 3 args")
            cond = self.eval_node(args[0], stack)
            return self.eval_node(args[1], stack) if cond else self.eval_node(args[2], stack)
        if name == "IFERROR":
            if len(args) != 2:
                raise SheetError("#VALUE!", "IFERROR takes 2 args")
            try:
                v = self.eval_node(args[0], stack)
                if isinstance(v, CellErrorVal):
                    return self.eval_node(args[1], stack)
                return v
            except SheetError:
                return self.eval_node(args[1], stack)
        if name == "VLOOKUP":
            if len(args) != 3 or not isinstance(args[1], RangeNode):
                raise SheetError("#VALUE!", "VLOOKUP(key, range, col_idx)")
            needle = self.eval_node(args[0], stack)
            rng = args[1]
            col_offset = int(self.to_number(self.eval_node(args[2], stack))) - 1
            if col_offset < 0 or rng.c0 + col_offset > rng.c1:
                raise SheetError("#REF!", "VLOOKUP column out of range")
            for r in range(rng.r0, rng.r1 + 1):
                key_val = self.get_value(rng.sheet, rng.c0, r, stack)
                if key_val == needle:
                    return self.get_value(rng.sheet, rng.c0 + col_offset, r, stack)
            raise SheetError("#N/A", f"VLOOKUP '{needle}' not found")

        vals = self.collect_arg_values(args, stack)
        nums = [v for v in vals if isinstance(v, (int, float)) and not isinstance(v, bool)]

        if name == "SUM":
            total = 0.0
            for x in nums:
                total += x
            return total
        if name == "AVG":
            if not nums:
                raise SheetError("#DIV/0!", "AVG of empty range")
            total = 0.0
            for x in nums:
                total += x
            return total / len(nums)
        if name == "MIN":
            if not nums:
                return 0
            best = nums[0]
            for x in nums[1:]:
                if x < best:
                    best = x
            return best
        if name == "MAX":
            if not nums:
                return 0
            best = nums[0]
            for x in nums[1:]:
                if x > best:
                    best = x
            return best
        if name == "COUNT":
            return len(nums)
        if name == "ABS":
            return abs(self.to_number(vals[0]))
        if name == "ROUND":
            val = float(self.to_number(vals[0]))
            digits = int(self.to_number(vals[1])) if len(vals) > 1 else 0
            return round(val, digits)
        if name == "LEN":
            return len(str(vals[0]))
        if name == "UPPER":
            return str(vals[0]).upper()
        if name == "LOWER":
            return str(vals[0]).lower()
        if name == "CONCAT":
            return "".join(["" if v is None else str(v) for v in vals])
        if name == "MEDIAN":
            if not nums:
                raise SheetError("#DIV/0!", "MEDIAN of empty")
            s = sorted(nums)
            mid = len(s) // 2
            if len(s) % 2 == 1:
                return float(s[mid])
            return (s[mid - 1] + s[mid]) / 2.0
        if name == "STDEV":
            if len(nums) < 2:
                raise SheetError("#DIV/0!", "STDEV needs >= 2 values")
            mean = sum(nums) / len(nums)
            var = sum([(x - mean) ** 2 for x in nums]) / (len(nums) - 1)
            return math.sqrt(var)
        raise SheetError("#NAME?", f"Unknown function {name}")

    def format_display(self, cell):
        if cell is None or cell.value is None:
            return ""
        v = cell.value
        if isinstance(v, CellErrorVal):
            return v.code
        if isinstance(v, bool):
            return "TRUE" if v else "FALSE"
        if isinstance(v, (int, float)):
            if cell.fmt == "$":
                return f"${v:.2f}"
            if cell.fmt == "%":
                return f"{v * 100.0:.1f}%"
            if isinstance(v, float):
                return f"{v:.2f}"
            return str(v)
        return str(v)

    def render_sheet(self, sheet_name):
        self.eval_all()
        sheet = self.sheets[sheet_name]
        ncols, nrows = sheet.bounds()
        grid = []
        widths = [3] + [len(index_to_col(c)) for c in range(ncols)]
        for r in range(nrows):
            row_strs = [str(r + 1)]
            for c in range(ncols):
                cell = sheet.get_cell(c, r)
                txt = self.format_display(cell)
                row_strs.append(txt)
                if len(txt) > widths[c + 1]:
                    widths[c + 1] = len(txt)
            grid.append(row_strs)

        sep = "+-" + "-+-".join(["-" * w for w in widths]) + "-+"
        hdr_cells = ["Row".ljust(widths[0])] + [index_to_col(c).ljust(widths[c + 1]) for c in range(ncols)]
        lines = [f"=== Sheet: {sheet_name} ===", sep, "| " + " | ".join(hdr_cells) + " |", sep]
        for row_strs in grid:
            cells = [row_strs[i].ljust(widths[i]) for i in range(len(widths))]
            lines.append("| " + " | ".join(cells) + " |")
        lines.append(sep)
        return "\n".join(lines)

    def save_json(self, path):
        data = {}
        for sname in sorted(self.sheets.keys()):
            sheet = self.sheets[sname]
            sdata = {}
            for c, r in sorted(sheet.cells.keys()):
                cell = sheet.cells[(c, r)]
                sdata[format_coord(c, r)] = {"raw": cell.raw, "fmt": cell.fmt}
            data[sname] = sdata
        with open(path, "w") as f:
            f.write(json.dumps(data, sort_keys=True))

    def load_json(self, path):
        with open(path, "r") as f:
            data = json.loads(f.read())
        for sname in sorted(data.keys()):
            sdata = data[sname]
            for coord in sorted(sdata.keys()):
                entry = sdata[coord]
                self.set_cell(sname, coord, entry["raw"], entry["fmt"], record_undo=False)


# ============================================================================
# 5. MULTI-SHEET FINANCIAL MODEL WORKLOAD
# ============================================================================

def build_model():
    wb = Workbook()

    # Sheet 1: Pricing catalog
    wb.set_cell("Pricing", "A1", "SKU")
    wb.set_cell("Pricing", "B1", "Name")
    wb.set_cell("Pricing", "C1", "UnitCost")
    wb.set_cell("Pricing", "D1", "UnitPrice")
    wb.set_cell("Pricing", "E1", "Margin%")

    catalog = [
        ("KB-01", "Mech Keyboard", 52.0, 120.0),
        ("MS-02", "Ergo Mouse", 24.0, 65.0),
        ("DK-03", "USB-C Dock", 38.0, 85.0),
        ("BK-04", "Rust Handbook", 14.0, 48.0),
        ("LP-05", "LED Desk Lamp", 16.0, 40.0),
    ]
    for idx, (sku, name, cost, price) in enumerate(catalog):
        r = idx + 2
        wb.set_cell("Pricing", f"A{r}", sku)
        wb.set_cell("Pricing", f"B{r}", name)
        wb.set_cell("Pricing", f"C{r}", cost, "$")
        wb.set_cell("Pricing", f"D{r}", price, "$")
        wb.set_cell("Pricing", f"E{r}", f"=(D{r}-C{r})/D{r}", "%")

    # Sheet 2: Sales ledger with cross-sheet VLOOKUPs
    wb.set_cell("Sales", "A1", "SKU")
    wb.set_cell("Sales", "B1", "Product")
    wb.set_cell("Sales", "C1", "Qty")
    wb.set_cell("Sales", "D1", "Price")
    wb.set_cell("Sales", "E1", "Revenue")
    wb.set_cell("Sales", "F1", "Profit")
    wb.set_cell("Sales", "G1", "Tier")

    orders = [
        ("KB-01", 4),
        ("MS-02", 7),
        ("DK-03", 5),
        ("BK-04", 10),
        ("LP-05", 6),
        ("KB-01", 3),
    ]
    for idx, (sku, qty) in enumerate(orders):
        r = idx + 2
        wb.set_cell("Sales", f"A{r}", sku)
        wb.set_cell("Sales", f"B{r}", f"=VLOOKUP(A{r}, Pricing!A2:D6, 2)")
        wb.set_cell("Sales", f"C{r}", qty)
        wb.set_cell("Sales", f"D{r}", f"=VLOOKUP(A{r}, Pricing!A2:D6, 4)", "$")
        wb.set_cell("Sales", f"E{r}", f"=C{r}*D{r}", "$")
        wb.set_cell("Sales", f"F{r}", f"=E{r}-C{r}*VLOOKUP(A{r}, Pricing!A2:D6, 3)", "$")
        wb.set_cell("Sales", f"G{r}", f'=IF(E{r}>=400, "HIGH", "STD")')

    # Sheet 3: Executive Summary (aggregates, stats, IFERROR, cycle trap)
    wb.set_cell("Summary", "A1", "Metric")
    wb.set_cell("Summary", "B1", "Value")
    wb.set_cell("Summary", "A2", "Total Revenue")
    wb.set_cell("Summary", "B2", "=SUM(Sales!E2:E7)", "$")
    wb.set_cell("Summary", "A3", "Total Profit")
    wb.set_cell("Summary", "B3", "=SUM(Sales!F2:F7)", "$")
    wb.set_cell("Summary", "A4", "Overall Margin")
    wb.set_cell("Summary", "B4", "=B3/B2", "%")
    wb.set_cell("Summary", "A5", "Avg Order Rev")
    wb.set_cell("Summary", "B5", "=AVG(Sales!E2:E7)", "$")
    wb.set_cell("Summary", "A6", "Median Order Rev")
    wb.set_cell("Summary", "B6", "=MEDIAN(Sales!E2:E7)", "$")
    wb.set_cell("Summary", "A7", "StdDev Order Rev")
    wb.set_cell("Summary", "B7", "=STDEV(Sales!E2:E7)", "$")
    wb.set_cell("Summary", "A8", "Safe DivZero")
    wb.set_cell("Summary", "B8", '=IFERROR(100/0, "RECOVERED")')
    wb.set_cell("Summary", "A9", "Cycle Guard")
    wb.set_cell("Summary", "B9", "=C9+1")
    wb.set_cell("Summary", "C9", "=B9+1")

    return wb


def main():
    wb = build_model()
    print(wb.render_sheet("Pricing"))
    print(wb.render_sheet("Sales"))
    print(wb.render_sheet("Summary"))

    # Reactive update: raise KB-01 price from $120 -> $150 and watch cascade
    wb.set_cell("Pricing", "D2", 150.0, "$")
    wb.eval_all()
    rev_after = wb.get_value("Summary", 1, 1)
    profit_after = wb.get_value("Summary", 1, 2)
    print(f"After price hike: Revenue=${rev_after:.2f}, Profit=${profit_after:.2f}")

    # Undo & Redo verification
    wb.undo()
    wb.eval_all()
    rev_undo = wb.get_value("Summary", 1, 1)
    wb.redo()
    wb.eval_all()
    rev_redo = wb.get_value("Summary", 1, 1)
    print(f"After undo: Revenue=${rev_undo:.2f} | After redo: Revenue=${rev_redo:.2f}")

    # File persistence JSON save/reload round-trip
    tmp_path = os.path.join(tempfile.gettempdir(), "mini_excel_roundtrip.json")
    wb.save_json(tmp_path)
    wb2 = Workbook()
    wb2.load_json(tmp_path)
    wb2.eval_all()
    os.remove(tmp_path)
    reloaded_rev = wb2.get_value("Summary", 1, 1)
    reloaded_cycle = wb2.get_value("Summary", 1, 8)
    print(f"Reloaded from disk: Revenue=${reloaded_rev:.2f}, CycleGuard={reloaded_cycle}")


if __name__ == "__main__":
    main()
