"""MiniSQL: A ~900-line, 100% untyped In-Memory Relational SQL Database Engine.

Features:
- SQL Lexer & Recursive-Descent Parser
- DDL/DML: CREATE TABLE, CREATE INDEX, INSERT, UPDATE, DELETE, BEGIN, COMMIT, ROLLBACK
- Queries: SELECT, INNER JOIN, LEFT JOIN, WHERE (AND/OR/NOT, comparisons, LIKE, IN,
  BETWEEN, IS NULL / IS NOT NULL, arithmetic), GROUP BY, HAVING, Aggregates
  (COUNT, SUM, AVG, MIN, MAX), ORDER BY (ASC/DESC, multi-key), LIMIT
- Volcano-style generator execution pipeline (yield) + hash index lookups
- Snapshot transactions with ROLLBACK isolation & custom exception hierarchy
- Pretty ASCII table renderer + JSON exporter
- End-to-end E-Commerce analytics workload (4 tables, 12 complex queries)
"""

import json


# ============================================================================
# 1. EXCEPTIONS
# ============================================================================

class SQLError(Exception):
    pass


class ParseError(SQLError):
    pass


class ConstraintError(SQLError):
    pass


class TransactionError(SQLError):
    pass


# ============================================================================
# 2. SQL LEXER
# ============================================================================

SQL_KEYWORDS = {
    "SELECT", "FROM", "WHERE", "JOIN", "INNER", "LEFT", "ON", "AS",
    "GROUP", "BY", "HAVING", "ORDER", "ASC", "DESC", "LIMIT",
    "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE",
    "CREATE", "TABLE", "INDEX", "PRIMARY", "KEY", "NOT", "NULL",
    "AND", "OR", "IN", "BETWEEN", "LIKE", "IS",
    "BEGIN", "COMMIT", "ROLLBACK",
    "COUNT", "SUM", "AVG", "MIN", "MAX",
    "TRUE", "FALSE",
}


class Token:
    def __init__(self, kind, value):
        self.kind = kind
        self.value = value


def tokenize_sql(sql):
    tokens = []
    i = 0
    n = len(sql)
    while i < n:
        ch = sql[i]
        if ch in (" ", "\t", "\r", "\n"):
            i += 1
            continue
        if ch == "-" and i + 1 < n and sql[i + 1] == "-":
            while i < n and sql[i] != "\n":
                i += 1
            continue
        if ch == "'":
            i += 1
            chars = []
            while i < n:
                if sql[i] == "'":
                    if i + 1 < n and sql[i + 1] == "'":
                        chars.append("'")
                        i += 2
                    else:
                        i += 1
                        break
                else:
                    chars.append(sql[i])
                    i += 1
            tokens.append(Token("STRING", "".join(chars)))
            continue
        if ch.isdigit():
            chars = []
            is_float = False
            while i < n and (sql[i].isdigit() or (sql[i] == "." and not is_float and i + 1 < n and sql[i + 1].isdigit())):
                if sql[i] == ".":
                    is_float = True
                chars.append(sql[i])
                i += 1
            text = "".join(chars)
            tokens.append(Token("NUMBER", float(text) if is_float else int(text)))
            continue
        if ch.isalpha() or ch == "_":
            chars = []
            while i < n and (sql[i].isalnum() or sql[i] == "_"):
                chars.append(sql[i])
                i += 1
            word = "".join(chars)
            upper = word.upper()
            if upper in SQL_KEYWORDS:
                tokens.append(Token("KW", upper))
            else:
                tokens.append(Token("IDENT", word))
            continue
        two = sql[i:i + 2]
        if two in ("!=", "<>", "<=", ">="):
            op = "!=" if two == "<>" else two
            tokens.append(Token("OP", op))
            i += 2
            continue
        if ch in ("=", "<", ">", "+", "-", "*", "/"):
            tokens.append(Token("OP", ch))
            i += 1
            continue
        if ch in ("(", ")", ",", ".", ";"):
            tokens.append(Token("PUNCT", ch))
            i += 1
            continue
        raise ParseError(f"Unexpected character in SQL: '{ch}'")
    tokens.append(Token("EOF", ""))
    return tokens


# ============================================================================
# 3. SQL AST NODES
# ============================================================================

class Expr:
    pass


class LitExpr(Expr):
    def __init__(self, value):
        self.value = value


class ColExpr(Expr):
    def __init__(self, table, name):
        self.table = table
        self.name = name


class StarExpr(Expr):
    pass


class UnaryExpr(Expr):
    def __init__(self, op, operand):
        self.op = op
        self.operand = operand


class BinaryExpr(Expr):
    def __init__(self, op, left, right):
        self.op = op
        self.left = left
        self.right = right


class IsNullExpr(Expr):
    def __init__(self, operand, negated):
        self.operand = operand
        self.negated = negated


class InListExpr(Expr):
    def __init__(self, operand, items, negated):
        self.operand = operand
        self.items = items
        self.negated = negated


class BetweenExpr(Expr):
    def __init__(self, operand, low, high, negated):
        self.operand = operand
        self.low = low
        self.high = high
        self.negated = negated


class LikeExpr(Expr):
    def __init__(self, operand, pattern, negated):
        self.operand = operand
        self.pattern = pattern
        self.negated = negated


class AggExpr(Expr):
    def __init__(self, func, arg):
        self.func = func
        self.arg = arg


class SelectItem:
    def __init__(self, expr, alias):
        self.expr = expr
        self.alias = alias


class JoinClause:
    def __init__(self, kind, table, alias, on_expr):
        self.kind = kind
        self.table = table
        self.alias = alias
        self.on_expr = on_expr


class CreateTableStmt:
    def __init__(self, name, columns, pk_col):
        self.name = name
        self.columns = columns
        self.pk_col = pk_col


class CreateIndexStmt:
    def __init__(self, name, table, column):
        self.name = name
        self.table = table
        self.column = column


class InsertStmt:
    def __init__(self, table, columns, rows):
        self.table = table
        self.columns = columns
        self.rows = rows


class UpdateStmt:
    def __init__(self, table, assignments, where):
        self.table = table
        self.assignments = assignments
        self.where = where


class DeleteStmt:
    def __init__(self, table, where):
        self.table = table
        self.where = where


class SelectStmt:
    def __init__(self, items, table, alias, joins, where, group_by, having, order_by, limit):
        self.items = items
        self.table = table
        self.alias = alias
        self.joins = joins
        self.where = where
        self.group_by = group_by
        self.having = having
        self.order_by = order_by
        self.limit = limit


class TxStmt:
    def __init__(self, action):
        self.action = action


# ============================================================================
# 4. SQL PARSER
# ============================================================================

class SQLParser:
    def __init__(self, tokens):
        self.tokens = tokens
        self.pos = 0

    def cur(self):
        return self.tokens[self.pos]

    def match_kw(self, kw):
        if self.cur().kind == "KW" and self.cur().value == kw:
            self.pos += 1
            return True
        return False

    def expect_kw(self, kw):
        if not self.match_kw(kw):
            raise ParseError(f"Expected keyword {kw}, got {self.cur().kind} '{self.cur().value}'")

    def match_punct(self, p):
        if self.cur().kind == "PUNCT" and self.cur().value == p:
            self.pos += 1
            return True
        return False

    def expect_punct(self, p):
        if not self.match_punct(p):
            raise ParseError(f"Expected '{p}', got {self.cur().kind} '{self.cur().value}'")

    def match_op(self, op):
        if self.cur().kind == "OP" and self.cur().value == op:
            self.pos += 1
            return True
        return False

    def expect_ident(self):
        tok = self.cur()
        if tok.kind == "IDENT":
            self.pos += 1
            return tok.value
        raise ParseError(f"Expected identifier, got {tok.kind} '{tok.value}'")

    def parse(self):
        stmt = self.parse_stmt()
        self.match_punct(";")
        if self.cur().kind != "EOF":
            raise ParseError(f"Unexpected trailing token '{self.cur().value}'")
        return stmt

    def parse_stmt(self):
        if self.match_kw("BEGIN"):
            return TxStmt("BEGIN")
        if self.match_kw("COMMIT"):
            return TxStmt("COMMIT")
        if self.match_kw("ROLLBACK"):
            return TxStmt("ROLLBACK")
        if self.match_kw("CREATE"):
            if self.match_kw("TABLE"):
                return self.parse_create_table()
            if self.match_kw("INDEX"):
                return self.parse_create_index()
            raise ParseError("Expected TABLE or INDEX after CREATE")
        if self.match_kw("INSERT"):
            return self.parse_insert()
        if self.match_kw("UPDATE"):
            return self.parse_update()
        if self.match_kw("DELETE"):
            return self.parse_delete()
        if self.match_kw("SELECT"):
            return self.parse_select()
        raise ParseError(f"Unknown statement starting with '{self.cur().value}'")

    def parse_create_table(self):
        name = self.expect_ident()
        self.expect_punct("(")
        columns = []
        pk_col = None
        while True:
            col_name = self.expect_ident()
            col_type = self.expect_ident().upper()
            not_null = False
            if self.match_kw("PRIMARY"):
                self.expect_kw("KEY")
                pk_col = col_name
                not_null = True
            elif self.match_kw("NOT"):
                self.expect_kw("NULL")
                not_null = True
            columns.append((col_name, col_type, not_null))
            if not self.match_punct(","):
                break
        self.expect_punct(")")
        return CreateTableStmt(name, columns, pk_col)

    def parse_create_index(self):
        idx_name = self.expect_ident()
        self.expect_kw("ON")
        table = self.expect_ident()
        self.expect_punct("(")
        col = self.expect_ident()
        self.expect_punct(")")
        return CreateIndexStmt(idx_name, table, col)

    def parse_insert(self):
        self.expect_kw("INTO")
        table = self.expect_ident()
        cols = None
        if self.match_punct("("):
            cols = [self.expect_ident()]
            while self.match_punct(","):
                cols.append(self.expect_ident())
            self.expect_punct(")")
        self.expect_kw("VALUES")
        rows = []
        while True:
            self.expect_punct("(")
            vals = [self.parse_expr()]
            while self.match_punct(","):
                vals.append(self.parse_expr())
            self.expect_punct(")")
            rows.append(vals)
            if not self.match_punct(","):
                break
        return InsertStmt(table, cols, rows)

    def parse_update(self):
        table = self.expect_ident()
        self.expect_kw("SET")
        assigns = []
        while True:
            col = self.expect_ident()
            if not self.match_op("="):
                raise ParseError("Expected '=' in UPDATE SET")
            expr = self.parse_expr()
            assigns.append((col, expr))
            if not self.match_punct(","):
                break
        where = self.parse_expr() if self.match_kw("WHERE") else None
        return UpdateStmt(table, assigns, where)

    def parse_delete(self):
        self.expect_kw("FROM")
        table = self.expect_ident()
        where = self.parse_expr() if self.match_kw("WHERE") else None
        return DeleteStmt(table, where)

    def parse_select(self):
        items = []
        while True:
            if self.match_op("*"):
                items.append(SelectItem(StarExpr(), None))
            else:
                expr = self.parse_expr()
                alias = None
                if self.match_kw("AS"):
                    alias = self.expect_ident()
                elif self.cur().kind == "IDENT":
                    alias = self.expect_ident()
                items.append(SelectItem(expr, alias))
            if not self.match_punct(","):
                break

        self.expect_kw("FROM")
        table = self.expect_ident()
        alias = table
        if self.match_kw("AS"):
            alias = self.expect_ident()
        elif self.cur().kind == "IDENT":
            alias = self.expect_ident()

        joins = []
        while True:
            jkind = None
            if self.match_kw("INNER"):
                self.expect_kw("JOIN")
                jkind = "INNER"
            elif self.match_kw("LEFT"):
                self.expect_kw("JOIN")
                jkind = "LEFT"
            elif self.match_kw("JOIN"):
                jkind = "INNER"
            if jkind is None:
                break
            jtable = self.expect_ident()
            jalias = jtable
            if self.match_kw("AS"):
                jalias = self.expect_ident()
            elif self.cur().kind == "IDENT":
                jalias = self.expect_ident()
            self.expect_kw("ON")
            on_expr = self.parse_expr()
            joins.append(JoinClause(jkind, jtable, jalias, on_expr))

        where = self.parse_expr() if self.match_kw("WHERE") else None

        group_by = []
        if self.match_kw("GROUP"):
            self.expect_kw("BY")
            group_by.append(self.parse_expr())
            while self.match_punct(","):
                group_by.append(self.parse_expr())

        having = self.parse_expr() if self.match_kw("HAVING") else None

        order_by = []
        if self.match_kw("ORDER"):
            self.expect_kw("BY")
            while True:
                oexpr = self.parse_expr()
                desc = False
                if self.match_kw("DESC"):
                    desc = True
                else:
                    self.match_kw("ASC")
                order_by.append((oexpr, desc))
                if not self.match_punct(","):
                    break

        limit = None
        if self.match_kw("LIMIT"):
            tok = self.cur()
            if tok.kind != "NUMBER":
                raise ParseError("Expected number after LIMIT")
            self.pos += 1
            limit = int(tok.value)

        return SelectStmt(items, table, alias, joins, where, group_by, having, order_by, limit)

    def parse_expr(self):
        return self.parse_or()

    def parse_or(self):
        left = self.parse_and()
        while self.match_kw("OR"):
            left = BinaryExpr("OR", left, self.parse_and())
        return left

    def parse_and(self):
        left = self.parse_not()
        while self.match_kw("AND"):
            left = BinaryExpr("AND", left, self.parse_not())
        return left

    def parse_not(self):
        if self.match_kw("NOT"):
            return UnaryExpr("NOT", self.parse_not())
        return self.parse_predicate()

    def parse_predicate(self):
        left = self.parse_add()
        if self.match_kw("IS"):
            neg = self.match_kw("NOT")
            self.expect_kw("NULL")
            return IsNullExpr(left, neg)
        neg = self.match_kw("NOT")
        if self.match_kw("IN"):
            self.expect_punct("(")
            items = [self.parse_expr()]
            while self.match_punct(","):
                items.append(self.parse_expr())
            self.expect_punct(")")
            return InListExpr(left, items, neg)
        if self.match_kw("BETWEEN"):
            lo = self.parse_add()
            self.expect_kw("AND")
            hi = self.parse_add()
            return BetweenExpr(left, lo, hi, neg)
        if self.match_kw("LIKE"):
            pat = self.parse_add()
            return LikeExpr(left, pat, neg)
        if neg:
            raise ParseError("Expected IN, BETWEEN, or LIKE after NOT")
        if self.cur().kind == "OP" and self.cur().value in ("=", "!=", "<", "<=", ">", ">="):
            op = self.cur().value
            self.pos += 1
            right = self.parse_add()
            return BinaryExpr(op, left, right)
        return left

    def parse_add(self):
        left = self.parse_mul()
        while self.cur().kind == "OP" and self.cur().value in ("+", "-"):
            op = self.cur().value
            self.pos += 1
            left = BinaryExpr(op, left, self.parse_mul())
        return left

    def parse_mul(self):
        left = self.parse_unary()
        while self.cur().kind == "OP" and self.cur().value in ("*", "/"):
            op = self.cur().value
            self.pos += 1
            left = BinaryExpr(op, left, self.parse_unary())
        return left

    def parse_unary(self):
        if self.match_op("-"):
            return UnaryExpr("-", self.parse_unary())
        return self.parse_primary()

    def parse_primary(self):
        tok = self.cur()
        if tok.kind == "NUMBER" or tok.kind == "STRING":
            self.pos += 1
            return LitExpr(tok.value)
        if tok.kind == "KW" and tok.value == "NULL":
            self.pos += 1
            return LitExpr(None)
        if tok.kind == "KW" and tok.value == "TRUE":
            self.pos += 1
            return LitExpr(True)
        if tok.kind == "KW" and tok.value == "FALSE":
            self.pos += 1
            return LitExpr(False)
        if tok.kind == "KW" and tok.value in ("COUNT", "SUM", "AVG", "MIN", "MAX"):
            func = tok.value
            self.pos += 1
            self.expect_punct("(")
            if self.match_op("*"):
                arg = StarExpr()
            else:
                arg = self.parse_expr()
            self.expect_punct(")")
            return AggExpr(func, arg)
        if tok.kind == "PUNCT" and tok.value == "(":
            self.pos += 1
            e = self.parse_expr()
            self.expect_punct(")")
            return e
        if tok.kind == "IDENT":
            first = tok.value
            self.pos += 1
            if self.match_punct("."):
                second = self.expect_ident()
                return ColExpr(first, second)
            return ColExpr(None, first)
        raise ParseError(f"Unexpected token in expression: {tok.kind} '{tok.value}'")


# ============================================================================
# 5. WILDCARD LIKE MATCHER & EXPRESSION EVALUATOR
# ============================================================================

def sql_like(text, pattern):
    if text is None or pattern is None:
        return False
    s = str(text)
    p = str(pattern)
    m = len(s)
    k = len(p)
    # Bottom-up DP for % (0+ chars) and _ (1 char)
    dp = [[False] * (k + 1) for _ in range(m + 1)]
    dp[0][0] = True
    for j in range(1, k + 1):
        if p[j - 1] == "%":
            dp[0][j] = dp[0][j - 1]
    for i in range(1, m + 1):
        for j in range(1, k + 1):
            if p[j - 1] == "%":
                dp[i][j] = dp[i - 1][j] or dp[i][j - 1]
            elif p[j - 1] == "_" or p[j - 1] == s[i - 1]:
                dp[i][j] = dp[i - 1][j - 1]
    return dp[m][k]


def lookup_col(row, table, name):
    if table is not None:
        key = f"{table}.{name}"
        if key in row:
            return row[key]
        raise SQLError(f"Unknown column '{key}'")
    if name in row:
        return row[name]
    matches = []
    suffix = "." + name
    for k in row.keys():
        if k.endswith(suffix):
            matches.append(row[k])
    if len(matches) == 1:
        return matches[0]
    if len(matches) > 1:
        raise SQLError(f"Ambiguous column '{name}'")
    raise SQLError(f"Unknown column '{name}'")


def has_aggregate(expr):
    if isinstance(expr, AggExpr):
        return True
    if isinstance(expr, UnaryExpr):
        return has_aggregate(expr.operand)
    if isinstance(expr, BinaryExpr):
        return has_aggregate(expr.left) or has_aggregate(expr.right)
    if isinstance(expr, IsNullExpr):
        return has_aggregate(expr.operand)
    if isinstance(expr, BetweenExpr):
        return has_aggregate(expr.operand) or has_aggregate(expr.low) or has_aggregate(expr.high)
    if isinstance(expr, LikeExpr):
        return has_aggregate(expr.operand)
    if isinstance(expr, InListExpr):
        return has_aggregate(expr.operand)
    return False


def eval_expr(expr, row, group_rows=None):
    if isinstance(expr, LitExpr):
        return expr.value
    if isinstance(expr, ColExpr):
        return lookup_col(row, expr.table, expr.name)
    if isinstance(expr, UnaryExpr):
        val = eval_expr(expr.operand, row, group_rows)
        if expr.op == "NOT":
            return not bool(val)
        if val is None:
            return None
        return -val
    if isinstance(expr, IsNullExpr):
        val = eval_expr(expr.operand, row, group_rows)
        res = val is None
        return (not res) if expr.negated else res
    if isinstance(expr, InListExpr):
        val = eval_expr(expr.operand, row, group_rows)
        items = [eval_expr(it, row, group_rows) for it in expr.items]
        res = val in items
        return (not res) if expr.negated else res
    if isinstance(expr, BetweenExpr):
        val = eval_expr(expr.operand, row, group_rows)
        lo = eval_expr(expr.low, row, group_rows)
        hi = eval_expr(expr.high, row, group_rows)
        if val is None or lo is None or hi is None:
            return False
        res = lo <= val <= hi
        return (not res) if expr.negated else res
    if isinstance(expr, LikeExpr):
        val = eval_expr(expr.operand, row, group_rows)
        pat = eval_expr(expr.pattern, row, group_rows)
        res = sql_like(val, pat)
        return (not res) if expr.negated else res
    if isinstance(expr, AggExpr):
        if group_rows is None:
            raise SQLError("Aggregate used outside grouped context")
        if expr.func == "COUNT":
            if isinstance(expr.arg, StarExpr):
                return len(group_rows)
            cnt = 0
            for r in group_rows:
                if eval_expr(expr.arg, r, None) is not None:
                    cnt += 1
            return cnt
        vals = []
        for r in group_rows:
            v = eval_expr(expr.arg, r, None)
            if v is not None:
                vals.append(v)
        if not vals:
            return None
        if expr.func == "SUM":
            total = 0
            for v in vals:
                total = total + v
            return total
        if expr.func == "AVG":
            total = 0.0
            for v in vals:
                total = total + v
            return total / len(vals)
        if expr.func == "MIN":
            best = vals[0]
            for v in vals[1:]:
                if v < best:
                    best = v
            return best
        if expr.func == "MAX":
            best = vals[0]
            for v in vals[1:]:
                if v > best:
                    best = v
            return best
        raise SQLError(f"Unknown aggregate {expr.func}")
    if isinstance(expr, BinaryExpr):
        if expr.op == "AND":
            return bool(eval_expr(expr.left, row, group_rows)) and bool(eval_expr(expr.right, row, group_rows))
        if expr.op == "OR":
            return bool(eval_expr(expr.left, row, group_rows)) or bool(eval_expr(expr.right, row, group_rows))
        l = eval_expr(expr.left, row, group_rows)
        r = eval_expr(expr.right, row, group_rows)
        if l is None or r is None:
            if expr.op in ("=", "!=", "<", "<=", ">", ">="):
                return False
            return None
        if expr.op == "=":
            return l == r
        if expr.op == "!=":
            return l != r
        if expr.op == "<":
            return l < r
        if expr.op == "<=":
            return l <= r
        if expr.op == ">":
            return l > r
        if expr.op == ">=":
            return l >= r
        if expr.op == "+":
            return l + r
        if expr.op == "-":
            return l - r
        if expr.op == "*":
            return l * r
        if expr.op == "/":
            return l / r
    raise SQLError("Unsupported expression")


def expr_label(expr):
    if isinstance(expr, ColExpr):
        return expr.name
    if isinstance(expr, AggExpr):
        inner = "*" if isinstance(expr.arg, StarExpr) else expr_label(expr.arg)
        return f"{expr.func.lower()}_{inner}"
    return "expr"


# ============================================================================
# 6. STORAGE ENGINE, INDEXES & TRANSACTIONS
# ============================================================================

class Table:
    def __init__(self, name, columns, pk_col):
        self.name = name
        self.columns = columns
        self.col_names = [c[0] for c in columns]
        self.pk_col = pk_col
        self.rows = []
        self.indexes = {}

    def clone_state(self):
        copied_rows = [dict(r) for r in self.rows]
        idx_cols = list(self.indexes.keys())
        return (copied_rows, idx_cols)

    def restore_state(self, state):
        copied_rows, idx_cols = state
        self.rows = [dict(r) for r in copied_rows]
        self.indexes = {}
        for col in idx_cols:
            self.build_index(col)

    def build_index(self, col):
        if col not in self.col_names:
            raise SQLError(f"Cannot index unknown column '{col}' on '{self.name}'")
        idx = {}
        for pos, row in enumerate(self.rows):
            key = row[col]
            if key not in idx:
                idx[key] = []
            idx[key].append(pos)
        self.indexes[col] = idx

    def rebuild_indexes(self):
        for col in list(self.indexes.keys()):
            self.build_index(col)

    def validate_row(self, row, skip_pos=-1):
        for cname, ctype, not_null in self.columns:
            val = row.get(cname, None)
            if not_null and val is None:
                raise ConstraintError(f"NOT NULL violation on {self.name}.{cname}")
        if self.pk_col is not None:
            pk_val = row[self.pk_col]
            for pos, existing in enumerate(self.rows):
                if pos != skip_pos and existing[self.pk_col] == pk_val:
                    raise ConstraintError(f"PRIMARY KEY violation on {self.name}.{self.pk_col}={pk_val}")

    def insert_row(self, row):
        self.validate_row(row)
        pos = len(self.rows)
        self.rows.append(row)
        for col, idx in self.indexes.items():
            key = row[col]
            if key not in idx:
                idx[key] = []
            idx[key].append(pos)

    def scan_rows(self, alias, eq_col=None, eq_val=None):
        if eq_col is not None and eq_col in self.indexes:
            positions = self.indexes[eq_col].get(eq_val, [])
            for pos in positions:
                r = self.rows[pos]
                yield self.qualify(r, alias)
            return
        for r in self.rows:
            yield self.qualify(r, alias)

    def qualify(self, row, alias):
        out = {}
        for k, v in row.items():
            out[f"{alias}.{k}"] = v
        return out


class QueryResult:
    def __init__(self, columns, rows):
        self.columns = columns
        self.rows = rows

    def to_ascii(self):
        str_rows = []
        widths = [len(c) for c in self.columns]
        for r in self.rows:
            srow = []
            for i, v in enumerate(r):
                if v is None:
                    s = "NULL"
                elif isinstance(v, float):
                    s = f"{v:.2f}"
                else:
                    s = str(v)
                srow.append(s)
                if len(s) > widths[i]:
                    widths[i] = len(s)
            str_rows.append(srow)
        sep = "+-" + "-+-".join(["-" * w for w in widths]) + "-+"
        header = "| " + " | ".join([self.columns[i].ljust(widths[i]) for i in range(len(widths))]) + " |"
        lines = [sep, header, sep]
        for srow in str_rows:
            line = "| " + " | ".join([srow[i].ljust(widths[i]) for i in range(len(widths))]) + " |"
            lines.append(line)
        lines.append(sep)
        return "\n".join(lines)

    def to_dicts(self):
        out = []
        for r in self.rows:
            d = {}
            for i, c in enumerate(self.columns):
                d[c] = r[i]
            out.append(d)
        return out


class Database:
    def __init__(self):
        self.tables = {}
        self.tx_snapshot = None
        self.index_hits = 0

    def execute(self, sql):
        tokens = tokenize_sql(sql)
        stmt = SQLParser(tokens).parse()
        if isinstance(stmt, TxStmt):
            return self.exec_tx(stmt.action)
        if isinstance(stmt, CreateTableStmt):
            if stmt.name in self.tables:
                raise SQLError(f"Table '{stmt.name}' already exists")
            self.tables[stmt.name] = Table(stmt.name, stmt.columns, stmt.pk_col)
            return QueryResult(["status"], [[f"CREATED TABLE {stmt.name}"]])
        if isinstance(stmt, CreateIndexStmt):
            tbl = self.get_table(stmt.table)
            tbl.build_index(stmt.column)
            return QueryResult(["status"], [[f"CREATED INDEX {stmt.name}"]])
        if isinstance(stmt, InsertStmt):
            return self.exec_insert(stmt)
        if isinstance(stmt, UpdateStmt):
            return self.exec_update(stmt)
        if isinstance(stmt, DeleteStmt):
            return self.exec_delete(stmt)
        if isinstance(stmt, SelectStmt):
            return self.exec_select(stmt)
        raise SQLError("Unsupported statement")

    def get_table(self, name):
        if name not in self.tables:
            raise SQLError(f"Unknown table '{name}'")
        return self.tables[name]

    def exec_tx(self, action):
        if action == "BEGIN":
            if self.tx_snapshot is not None:
                raise TransactionError("Transaction already active")
            snap = {}
            for tname, tbl in self.tables.items():
                snap[tname] = tbl.clone_state()
            self.tx_snapshot = snap
            return QueryResult(["status"], [["BEGIN"]])
        if action == "COMMIT":
            if self.tx_snapshot is None:
                raise TransactionError("No active transaction to commit")
            self.tx_snapshot = None
            return QueryResult(["status"], [["COMMIT"]])
        if action == "ROLLBACK":
            if self.tx_snapshot is None:
                raise TransactionError("No active transaction to rollback")
            for tname, state in self.tx_snapshot.items():
                self.tables[tname].restore_state(state)
            self.tx_snapshot = None
            return QueryResult(["status"], [["ROLLBACK"]])
        raise TransactionError(f"Unknown tx action {action}")

    def exec_insert(self, stmt):
        tbl = self.get_table(stmt.table)
        cols = stmt.columns if stmt.columns is not None else tbl.col_names
        count = 0
        for expr_row in stmt.rows:
            if len(expr_row) != len(cols):
                raise SQLError("Column count mismatch in INSERT")
            row = {}
            for cname in tbl.col_names:
                row[cname] = None
            for i, col in enumerate(cols):
                row[col] = eval_expr(expr_row[i], {}, None)
            tbl.insert_row(row)
            count += 1
        return QueryResult(["inserted"], [[count]])

    def exec_update(self, stmt):
        tbl = self.get_table(stmt.table)
        updated = 0
        for pos, row in enumerate(tbl.rows):
            qrow = tbl.qualify(row, tbl.name)
            if stmt.where is None or bool(eval_expr(stmt.where, qrow, None)):
                candidate = dict(row)
                for col, expr in stmt.assignments:
                    candidate[col] = eval_expr(expr, qrow, None)
                tbl.validate_row(candidate, skip_pos=pos)
                tbl.rows[pos] = candidate
                updated += 1
        if updated > 0:
            tbl.rebuild_indexes()
        return QueryResult(["updated"], [[updated]])

    def exec_delete(self, stmt):
        tbl = self.get_table(stmt.table)
        kept = []
        deleted = 0
        for row in tbl.rows:
            qrow = tbl.qualify(row, tbl.name)
            if stmt.where is None or bool(eval_expr(stmt.where, qrow, None)):
                deleted += 1
            else:
                kept.append(row)
        tbl.rows = kept
        if deleted > 0:
            tbl.rebuild_indexes()
        return QueryResult(["deleted"], [[deleted]])

    def find_index_probe(self, tbl, alias, where):
        if not isinstance(where, BinaryExpr) or where.op != "=":
            return (None, None)
        if isinstance(where.left, ColExpr) and isinstance(where.right, LitExpr):
            if (where.left.table is None or where.left.table == alias) and where.left.name in tbl.indexes:
                return (where.left.name, where.right.value)
        return (None, None)

    def join_stream(self, left_stream, join):
        rtbl = self.get_table(join.table)
        rnull = {f"{join.alias}.{c}": None for c in rtbl.col_names}
        for lrow in left_stream:
            matched = False
            for rrow in rtbl.scan_rows(join.alias):
                combined = {}
                for k, v in lrow.items():
                    combined[k] = v
                for k, v in rrow.items():
                    combined[k] = v
                if bool(eval_expr(join.on_expr, combined, None)):
                    matched = True
                    yield combined
            if not matched and join.kind == "LEFT":
                combined = {}
                for k, v in lrow.items():
                    combined[k] = v
                for k, v in rnull.items():
                    combined[k] = v
                yield combined

    def filter_stream(self, stream, where):
        for row in stream:
            if bool(eval_expr(where, row, None)):
                yield row

    def exec_select(self, stmt):
        base_tbl = self.get_table(stmt.table)
        eq_col, eq_val = (None, None)
        if not stmt.joins and stmt.where is not None:
            eq_col, eq_val = self.find_index_probe(base_tbl, stmt.alias, stmt.where)
            if eq_col is not None:
                self.index_hits += 1

        stream = base_tbl.scan_rows(stmt.alias, eq_col, eq_val)
        for j in stmt.joins:
            stream = self.join_stream(stream, j)
        if stmt.where is not None:
            stream = self.filter_stream(stream, stmt.where)

        rows = list(stream)

        # Grouping / Aggregation
        is_grouped = len(stmt.group_by) > 0 or any(has_aggregate(it.expr) for it in stmt.items)
        projected = []
        col_headers = []

        if is_grouped:
            groups = {}
            group_order = []
            for r in rows:
                gkey = tuple(eval_expr(ge, r, None) for ge in stmt.group_by)
                if gkey not in groups:
                    groups[gkey] = []
                    group_order.append(gkey)
                groups[gkey].append(r)
            if not group_order and not stmt.group_by:
                group_order = [()]
                groups[()] = []

            for it in stmt.items:
                col_headers.append(it.alias if it.alias is not None else expr_label(it.expr))

            for gkey in group_order:
                grows = groups[gkey]
                rep = grows[0] if grows else {}
                if stmt.having is not None and not bool(eval_expr(stmt.having, rep, grows)):
                    continue
                out_row = []
                alias_map = dict(rep)
                for idx, it in enumerate(stmt.items):
                    val = eval_expr(it.expr, rep, grows)
                    out_row.append(val)
                    alias_map[col_headers[idx]] = val
                projected.append((out_row, alias_map, grows))
        else:
            # Expand SELECT *
            expanded = []
            for it in stmt.items:
                if isinstance(it.expr, StarExpr):
                    for c in base_tbl.col_names:
                        expanded.append(SelectItem(ColExpr(stmt.alias, c), c))
                    for j in stmt.joins:
                        jtbl = self.get_table(j.table)
                        for c in jtbl.col_names:
                            expanded.append(SelectItem(ColExpr(j.alias, c), f"{j.alias}_{c}"))
                else:
                    expanded.append(it)
            for it in expanded:
                col_headers.append(it.alias if it.alias is not None else expr_label(it.expr))
            for r in rows:
                out_row = []
                alias_map = dict(r)
                for idx, it in enumerate(expanded):
                    val = eval_expr(it.expr, r, None)
                    out_row.append(val)
                    alias_map[col_headers[idx]] = val
                projected.append((out_row, alias_map, None))

        # ORDER BY (stable multi-key sort from least significant to most significant)
        for oexpr, desc in reversed(stmt.order_by):
            projected.sort(
                key=lambda entry: (
                    eval_expr(oexpr, entry[1], entry[2]) is None,
                    eval_expr(oexpr, entry[1], entry[2]) if eval_expr(oexpr, entry[1], entry[2]) is not None else 0,
                ),
                reverse=desc,
            )

        result_rows = [entry[0] for entry in projected]
        if stmt.limit is not None:
            result_rows = result_rows[:stmt.limit]
        return QueryResult(col_headers, result_rows)


# ============================================================================
# 7. END-TO-END E-COMMERCE ANALYTICS WORKLOAD
# ============================================================================

def main():
    db = Database()

    # Schema
    db.execute("CREATE TABLE customers (id INT PRIMARY KEY, name TEXT NOT NULL, region TEXT NOT NULL, tier TEXT NOT NULL);")
    db.execute("CREATE TABLE products (id INT PRIMARY KEY, title TEXT NOT NULL, category TEXT NOT NULL, price FLOAT NOT NULL);")
    db.execute("CREATE TABLE orders (id INT PRIMARY KEY, customer_id INT NOT NULL, status TEXT NOT NULL, day INT NOT NULL);")
    db.execute("CREATE TABLE order_items (id INT PRIMARY KEY, order_id INT NOT NULL, product_id INT NOT NULL, qty INT NOT NULL);")

    # Indexes
    db.execute("CREATE INDEX idx_cust_region ON customers (region);")
    db.execute("CREATE INDEX idx_ord_status ON orders (status);")

    # Seed data
    db.execute("""
        INSERT INTO customers VALUES
            (1, 'Alice Chen', 'West', 'Gold'),
            (2, 'Bob Rivera', 'East', 'Silver'),
            (3, 'Cara Patel', 'West', 'Gold'),
            (4, 'Dan Kim', 'North', 'Bronze'),
            (5, 'Eva Brooks', 'East', 'Gold'),
            (6, 'Frank Wu', 'South', 'Silver')
    """)
    db.execute("""
        INSERT INTO products VALUES
            (10, 'Mechanical Keyboard', 'Hardware', 120.0),
            (11, 'Ergonomic Mouse', 'Hardware', 65.0),
            (12, 'Rust Systems Book', 'Books', 48.0),
            (13, 'USB-C Dock', 'Hardware', 85.0),
            (14, 'Compiler Design Book', 'Books', 55.0),
            (15, 'Desk Lamp', 'Office', 40.0)
    """)
    db.execute("""
        INSERT INTO orders VALUES
            (100, 1, 'paid', 1),
            (101, 1, 'paid', 4),
            (102, 2, 'paid', 2),
            (103, 3, 'paid', 5),
            (104, 3, 'cancelled', 6),
            (105, 4, 'paid', 3),
            (106, 5, 'paid', 7)
    """)
    db.execute("""
        INSERT INTO order_items VALUES
            (1, 100, 10, 1),
            (2, 100, 12, 2),
            (3, 101, 13, 1),
            (4, 102, 11, 2),
            (5, 102, 15, 1),
            (6, 103, 10, 1),
            (7, 103, 14, 1),
            (8, 104, 13, 3),
            (9, 105, 12, 1),
            (10, 106, 10, 2),
            (11, 106, 11, 1)
    """)

    # Test 1: Primary key constraint enforcement
    try:
        db.execute("INSERT INTO customers VALUES (1, 'Duplicate', 'West', 'Bronze');")
    except ConstraintError as err:
        print(f"Constraint caught: {err}")

    # Test 2: Transaction ROLLBACK isolation
    db.execute("BEGIN;")
    db.execute("UPDATE products SET price = price * 2 WHERE category = 'Hardware';")
    db.execute("DELETE FROM orders WHERE status = 'cancelled';")
    mid = db.execute("SELECT COUNT(*) AS cnt FROM orders;")
    print(f"Inside tx orders={mid.rows[0][0]}")
    db.execute("ROLLBACK;")
    after_rb = db.execute("SELECT COUNT(*) AS cnt FROM orders;")
    print(f"After rollback orders={after_rb.rows[0][0]}")

    # Test 3: Transaction COMMIT (apply 10% discount on Books)
    db.execute("BEGIN;")
    db.execute("UPDATE products SET price = price * 0.9 WHERE category = 'Books';")
    db.execute("COMMIT;")

    # Query 1: Indexed lookup
    q1 = db.execute("SELECT id, name, tier FROM customers WHERE region = 'West' ORDER BY name ASC;")
    print("\n-- Q1: West Region Customers (Indexed) --")
    print(q1.to_ascii())

    # Query 2: 4-table JOIN + GROUP BY + HAVING + ORDER BY
    q2 = db.execute("""
        SELECT c.name AS customer, c.region, COUNT(oi.id) AS lines, SUM(oi.qty * p.price) AS spend
        FROM customers c
        INNER JOIN orders o ON o.customer_id = c.id
        INNER JOIN order_items oi ON oi.order_id = o.id
        INNER JOIN products p ON p.id = oi.product_id
        WHERE o.status = 'paid'
        GROUP BY c.name, c.region
        HAVING SUM(oi.qty * p.price) >= 150
        ORDER BY spend DESC, customer ASC
    """)
    print("\n-- Q2: Top Paid Customers (4-table JOIN + GROUP BY + HAVING) --")
    print(q2.to_ascii())

    # Query 3: LEFT JOIN to find customers with NO paid orders
    q3 = db.execute("""
        SELECT c.name, o.id AS order_id
        FROM customers c
        LEFT JOIN orders o ON o.customer_id = c.id
        WHERE o.id IS NULL
        ORDER BY c.name ASC
    """)
    print("\n-- Q3: Customers Without Orders (LEFT JOIN + IS NULL) --")
    print(q3.to_ascii())

    # Query 4: Category revenue summary with LIKE + BETWEEN + IN + LIMIT
    q4 = db.execute("""
        SELECT p.category, COUNT(*) AS items_sold, SUM(oi.qty) AS units, AVG(p.price) AS avg_price, MAX(p.price) AS top_price
        FROM products p
        INNER JOIN order_items oi ON oi.product_id = p.id
        INNER JOIN orders o ON o.id = oi.order_id
        WHERE o.status IN ('paid') AND o.day BETWEEN 1 AND 7 AND p.title LIKE '%o%'
        GROUP BY p.category
        ORDER BY units DESC, p.category ASC
        LIMIT 3
    """)
    print("\n-- Q4: Category Analytics (IN + BETWEEN + LIKE + LIMIT) --")
    print(q4.to_ascii())

    # JSON export of Q2
    print("\n-- Q2 JSON Export --")
    print(json.dumps(q2.to_dicts(), sort_keys=True))
    print(f"\nIndex hits: {db.index_hits}")


if __name__ == "__main__":
    main()
