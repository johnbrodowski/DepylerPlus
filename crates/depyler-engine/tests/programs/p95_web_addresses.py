"""Addresses taken apart, put together and quoted, as urllib.parse does it."""
import http.client
import json
from typing import Any, Optional
from urllib.error import URLError
from urllib.parse import (
    ParseResult, SplitResult, parse_qs, parse_qsl, quote, quote_plus, unquote, unquote_plus,
    urlencode, urljoin, urlparse, urlsplit, urlunparse, urlunsplit,
)
import urllib.parse

ADDRESSES = [
    "https://user:pa:ss@Example.COM:8080/a/b;p=1/c;q=2?x=1&y=&z#top", "http://[::1%25eth0]:80/", "mailto:a@b.c", "//host/path",
    "path/only?q#f", "HTTP:/one", " \thttp://a\n/b", "1a://x", "http://h:/x", "svn+ssh://h//p", "", "x:", "http://a?b#c", "http://h#a?b",
    "http://[::1", "http://[1.2.3.4]/", "http://[zz]/", "http://a[::1]/", "http://a\u2100b/", "http://h:99999/", "http://h:ab/", "http://h:0080/",
]
JOINS = ["g", "./g", "g/", "/g", "//g", "?y", "#s", ";x", "", ".", "..", "../g", "../../../g", "g/./h/../i", "http:g", "ftp://q", "g;x=1/../y", "a//b"]


def outcome(make) -> str:
    try:
        return str(make())
    except ValueError as error:
        return f"{type(error).__name__}: {error}"


def places(url: str) -> list[Any]:
    parts = urlsplit(url)
    return [parts.username, parts.password, parts.hostname, parts.port]


def without_secrets(url: str) -> str:
    parts = urlsplit(url)
    kept = [(name, "***" if name == "key" else value) for name, value in parse_qsl(parts.query, keep_blank_values=True)]
    return urlunsplit((parts.scheme, parts.netloc.rsplit("@", 1)[-1], parts.path, urlencode(kept), ""))


def main() -> None:
    for url in ADDRESSES:
        print(repr(url))
        print("  ", outcome(lambda: urlsplit(url)))
        print("  ", outcome(lambda: urlparse(url, scheme="ftp", allow_fragments=False)))
        print("  ", outcome(lambda: places(url)))
        print("  ", outcome(lambda: [urlsplit(url).geturl(), urlunparse(urlparse(url))]))
    for url in JOINS:
        print(repr(url), urljoin("http://a/b/c/d;p?q", url), urljoin("b/c", url))

    print(quote("/a b/é~&="), quote("/a b", safe=""), quote_plus("a b+c/"), quote(b"\xff x"), quote_plus("x y", safe=" "), urllib.parse.quote(""))
    print(repr(unquote("%C3%A9+%zz%2")), repr(unquote_plus("a+b%2B")), repr(unquote("%ff\u00e9%41")))
    print(urlencode({"a": "b c", "n": None, "f": 1.5, "é": b"\xff"}), urlencode([("k", [1, "x y"]), ("k", ())], doseq=True))
    print(urlencode({"q": "a b/c"}, quote_via=quote), urlencode({"q": "a b/c"}, safe="/"), urlencode({}))
    for query in ("a=1&b=&c&a=2", "a+b=%20%26&&=x", "a;b=1", ""):
        print(parse_qs(query), parse_qs(query, keep_blank_values=True), parse_qsl(query, True, separator=";"))
    print(outcome(lambda: parse_qsl("a&b=1", strict_parsing=True)), outcome(lambda: parse_qs("a=1&b=2", max_num_fields=1)))
    print(outcome(lambda: urlunsplit(("http", "h", "p", "q"))))
    print(without_secrets("https://me:pw@h.example/p?key=abc&x=&y=1#part"))

    parts = urlsplit("https://h:1/a?b#c")
    scheme, netloc, path, query, fragment = parts
    print(scheme, netloc, path, query, fragment, parts[1], parts[-1], parts[1:3], len(parts), list(parts), "h:1" in parts)
    print(parts == ("https", "h:1", "/a", "b", "c"), parts == urlsplit("https://h:1/a?b#c"), parts != urlsplit("x"))
    print(parts._replace(path="/z", query="").geturl(), urlparse("http://a/b;c").params, tuple(urlparse("x")))
    things: list[Any] = [parts, urlparse("x"), ("a", "b"), 5]
    for thing in things:
        print(type(thing).__name__, isinstance(thing, tuple), isinstance(thing, SplitResult), isinstance(thing, ParseResult))
    held: dict[str, Any] = {"parts": parts}
    print(held["parts"].netloc, held["parts"].port, held["parts"][0], held["parts"].geturl(), held["parts"] == parts, len(held["parts"]), held)
    print(json.dumps({"parts": parts, "all": [urlparse("x")]}), "%s|%s|%s|%s|%s" % parts)
    none_given({"link": None}, held.get("nothing"))
    errors()


def none_given(link: dict[str, Any], query: Optional[str]) -> None:
    """What a page without a link, or an address without a query, leads to."""
    print(urljoin("http://a/b", link["link"]), urljoin(link["link"], "c"), parse_qs(query), parse_qsl(query))
    for make in (lambda: unquote(query), lambda: unquote_plus(query), lambda: urlunsplit([None, "h", "/p", "", ""]), lambda: urlunsplit([])):
        try:
            print(make())
        except (TypeError, AttributeError, IndexError) as error:
            print(type(error).__name__, error)


def errors() -> None:
    made = [
        URLError("mine", "file"), URLError(reason="mine"), http.client.IncompleteRead(b"ab", 5), http.client.IncompleteRead(b"ab"),
        http.client.BadStatusLine(""), http.client.BadStatusLine("x"), http.client.LineTooLong("x"),
    ]
    for error in made:
        print(type(error).__name__, str(error), repr(error), error.args)


main()
