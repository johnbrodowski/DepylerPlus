# DEPYLER-ENGINE-WEB: Python's `urllib`

**Done:** 2027-01-02

`urllib` was the largest stop left among the odysseus scripts that need only Python's own library. It
converts now: 30 of 116 scripts convert and compile, up from 22
([the count](DEPYLER-ENGINE-ODYSSEUS.md)).

## How it works

- `runtime/urls.rs` takes addresses apart and puts them together, as `urllib.parse` does.
- `runtime/web.rs` speaks HTTP/1.1 by itself, one connection for each request, as `urllib.request` does.
- `runtime/tls.rs` is HTTPS. It uses the security library the computer has: Schannel, which is part of
  Windows, or OpenSSL (`libssl.so.3` or `libssl.so.1.1`) on Linux.

Nothing is downloaded. A program only gets the parts it uses, so one that only calls `quote` has no
code that could talk to another computer.

The certificate and the host name are always checked, with TLS 1.2 or later. Nothing can turn that off:
`urlopen(..., context=...)` is refused.

## What works

- **Addresses:** `quote`, `quote_plus`, `unquote`, `unquote_plus`, `urlencode`, `parse_qs`, `parse_qsl`,
  `urlsplit`, `urlparse`, `urlunsplit`, `urlunparse`, `urljoin`. What `urlsplit` and `urlparse` give
  is also the tuple it is in Python.
- **Requests:** `Request` with data, headers and method, `urlopen` with data and timeout, redirects.
- **Answers:** `read`, `readline`, `readlines`, a loop over the lines, `with`, `json.load(answer)`,
  `status`, `reason`, `url`, `headers` and the methods of both.
- **Errors:** `URLError`, `HTTPError`, which can be read as an answer, and those of `http.client`.
- **Proxies:** from the environment, from the Windows settings, or from a `ProxyHandler` given to `build_opener`.

## How it was checked

Against Python 3.12 on Windows, with test servers on the same computer:

- 12,000 made-up pairs of addresses, 168,000 lines of results, all the same.
- 80 kinds of answer, each read in 4 ways, among them answers cut off, in pieces, or that make no sense. All the same.
- What is sent, byte for byte, with redirects, proxies, timeouts and bad input. All the same.
- HTTPS to local servers and 8 public addresses. The same ones were refused: an expired certificate, one for another name,
  one that nobody vouches for, and servers that only offer old TLS.

Then on Linux, where the reference was Python 3.14. What differs there is Python's version
number and two things Python changed after 3.12: a redirected `HEAD` request stays one, and a host name such as
`a..b` gives another error text.

Three separate reviews came next. They reported faults in `urllib` and, on the way, older ones. The reproduced ones are
fixed, or listed below. The most important in `urllib`:

- A server that sends a byte now and then could hold an HTTPS request far beyond its timeout.
- On Windows, a host name with a zero byte in it, reached through a proxy, was checked only up to that byte.
- Two threads using one answer could crash the program.
- On Windows, a server that asks to agree on new keys broke the connection. The fix was tried by the reviewer on a
  copy without the certificate check, and not again since.

Older faults, none of them about the web:

- `lru_cache`, `cache` and `cached_property` were ignored, so a cached request was sent again, and each look at a cached
  property gave a new object. They keep their answers now.
- A member of `class Kind(str, Enum)` or of an `IntEnum` was never equal to its value, and could not be written as JSON.

Two more reviews tested those two repairs on about 25 programs of their own and reported 28 faults, some in the repairs and some
older. 24 are fixed, among them memory that a `cached_property` never gave back, a member with the value `0` or `""`
that counted as true, and `"file" in Kind`, which looked among the names and not the values. The other 4 are listed
in [where the engine stands](../engine-status.md).

## Known differences

- On Windows, the text for a self-signed certificate says `unable to get local issuer certificate`.
- A server that starts an HTTPS connection and then only trickles gives `TimeoutError`, where Python on Windows
  gives `SSLWantReadError`.
- A line break in a login for a proxy is refused. Python sends it.
- What is refused is listed in [where the engine stands](../engine-status.md).
