"""Built-in stand-in for `httpx`: its functions, `Client`, `Response` and errors, on top
of what the engine has for `urllib`. Nothing that waits with `async` is here. What is
sent names the same things as the real one, but asks for no compressed answer and uses a
new connection each time; one time limit serves for connecting, sending and reading."""
import json as _json
import time as _time
from base64 import b64encode
from datetime import datetime, timezone
from http.client import IncompleteRead
from urllib.error import URLError
from urllib.parse import quote, urlencode, urljoin, urlsplit
from urllib.request import Request as _Asked

__version__ = "0.28.1"


class HTTPError(Exception):
    def __init__(self, message):
        super().__init__(message)
        self._request = None

    @property
    def request(self):
        if self._request is None:
            raise RuntimeError("The .request property has not been set.")
        return self._request


class RequestError(HTTPError):
    def __init__(self, message, *, request=None):
        super().__init__(message)
        self._request = request


class TransportError(RequestError):
    pass


class TimeoutException(TransportError):
    pass


class ConnectTimeout(TimeoutException):
    pass


class ReadTimeout(TimeoutException):
    pass


class WriteTimeout(TimeoutException):
    pass


class PoolTimeout(TimeoutException):
    pass


class NetworkError(TransportError):
    pass


class ReadError(NetworkError):
    pass


class WriteError(NetworkError):
    pass


class ConnectError(NetworkError):
    pass


class CloseError(NetworkError):
    pass


class ProxyError(TransportError):
    pass


class UnsupportedProtocol(TransportError):
    pass


class ProtocolError(TransportError):
    pass


class LocalProtocolError(ProtocolError):
    pass


class RemoteProtocolError(ProtocolError):
    pass


class DecodingError(RequestError):
    pass


class TooManyRedirects(RequestError):
    pass


class HTTPStatusError(HTTPError):
    def __init__(self, message, *, request, response):
        super().__init__(message)
        self._request = request
        self.response = response


class InvalidURL(Exception):
    def __init__(self, message):
        super().__init__(message)


class StreamError(RuntimeError):
    def __init__(self, message):
        super().__init__(message)


class StreamConsumed(StreamError):
    def __init__(self):
        super().__init__(
            "Attempted to read or stream some content, but the content has already been streamed. "
            "For requests, this could be due to passing a generator as request content, and then "
            "receiving a redirect response or a secondary request as part of an authentication flow."
            "For responses, this could be due to attempting to stream the response content more than once."
        )


class StreamClosed(StreamError):
    def __init__(self):
        super().__init__("Attempted to read or stream content, but the stream has been closed.")


class ResponseNotRead(StreamError):
    def __init__(self):
        super().__init__("Attempted to access streaming response content, without having called `read()`.")


class _ClientDefault:
    pass


USE_CLIENT_DEFAULT = _ClientDefault()


class Timeout:
    def __init__(self, timeout=USE_CLIENT_DEFAULT, *, connect=USE_CLIENT_DEFAULT, read=USE_CLIENT_DEFAULT, write=USE_CLIENT_DEFAULT, pool=USE_CLIENT_DEFAULT):
        given = [connect, read, write, pool]
        if isinstance(timeout, Timeout):
            given = [timeout.connect, timeout.read, timeout.write, timeout.pool]
        elif isinstance(timeout, _ClientDefault):
            if any(isinstance(one, _ClientDefault) for one in given):
                raise ValueError("httpx.Timeout must either include a default, or set all four parameters explicitly.")
        else:
            given = [timeout if isinstance(one, _ClientDefault) else one for one in given]
        self.connect = given[0]
        self.read = given[1]
        self.write = given[2]
        self.pool = given[3]


class Headers:
    def __init__(self, headers=None):
        self._list = []
        if isinstance(headers, Headers):
            self._list = list(headers._list)
        elif headers is not None:
            pairs = headers.items() if isinstance(headers, dict) else headers
            for name, value in pairs:
                self._list.append((str(name), str(value)))

    def get(self, key, default=None):
        found = [value for name, value in self._list if name.lower() == key.lower()]
        return ", ".join(found) if found else default

    def get_list(self, key):
        return [value for name, value in self._list if name.lower() == key.lower()]

    def multi_items(self):
        return [(name.lower(), value) for name, value in self._list]

    def keys(self):
        return list(dict.fromkeys(name.lower() for name, _ in self._list))

    def items(self):
        return [(name, str(self.get(name))) for name in self.keys()]

    def values(self):
        return [value for _, value in self.items()]

    def __getitem__(self, key):
        found = self.get(key)
        if found is None:
            raise KeyError(key)
        return str(found)

    def __setitem__(self, key, value):
        self._list = [(name, have) for name, have in self._list if name.lower() != key.lower()]
        self._list.append((str(key), str(value)))

    def __contains__(self, key):
        return any(name.lower() == str(key).lower() for name, _ in self._list)

    def __iter__(self):
        return iter(self.keys())

    def __len__(self):
        return len(self._list)

    def _drop(self, key):
        self._list = [(name, have) for name, have in self._list if name.lower() != key.lower()]

    def _update(self, other):
        for name, value in Headers(other)._list:
            self[name] = value


class _Cookie:
    def __init__(self, name, value, domain, path, secure, ends):
        self.name = name
        self.value = value
        # "" goes to every host, ".a.b" to those under a.b, and "a.b" to that one
        self.domain = domain
        self.path = path
        self.secure = secure
        self.ends = ends

    def goes_to(self, host, path, secure):
        if self.ends is not None and self.ends <= _time.time():
            return False
        if self.secure and not secure:
            return False
        if self.path != "/" and not (path == self.path or path.startswith(self.path.rstrip("/") + "/")):
            return False
        if self.domain.startswith("."):
            return ("." + host).endswith(self.domain)
        return self.domain in ("", host)


def _moment(text):
    for form in ("%a, %d %b %Y %H:%M:%S GMT", "%a, %d-%b-%Y %H:%M:%S GMT", "%a, %d-%b-%y %H:%M:%S GMT"):
        try:
            return datetime.strptime(text, form).replace(tzinfo=timezone.utc).timestamp()
        except ValueError:
            continue
    return None


class Cookies:
    def __init__(self, cookies=None):
        self._all = []
        if isinstance(cookies, Cookies):
            self._all = list(cookies._all)
        elif cookies is not None:
            pairs = cookies.items() if isinstance(cookies, dict) else cookies
            for name, value in pairs:
                self.set(str(name), str(value))

    def set(self, name, value, domain="", path="/"):
        self._put(_Cookie(name, value, domain, path, False, None))

    def get(self, name, default=None):
        found = [one.value for one in self._all if one.name == name]
        if len(found) > 1:
            __depyler_stop__(f"httpx stand-in: several cookies named {name}")
        return found[0] if found else default

    def items(self):
        return [(one.name, one.value) for one in self._all]

    def __contains__(self, name):
        return any(one.name == name for one in self._all)

    def __len__(self):
        return len(self._all)

    def _put(self, cookie):
        for at, one in enumerate(self._all):
            if (one.name, one.domain, one.path) == (cookie.name, cookie.domain, cookie.path):
                self._all[at] = cookie
                return
        self._all.append(cookie)

    def _take(self, url, lines):
        parts = urlsplit(url)
        host = (parts.hostname or "").lower()
        for line in lines:
            first, *rest = line.split(";")
            name, sep, value = first.partition("=")
            if not sep or not name.strip():
                continue
            have = {}
            for piece in rest:
                key, _, told = piece.partition("=")
                have[key.strip().lower()] = told.strip()
            domain = have.get("domain", "").lower()
            if domain:
                domain = "." + domain.lstrip(".")
                if not ("." + host).endswith(domain) or "." not in domain[1:]:
                    continue
            path = have.get("path", "")
            if not path.startswith("/"):
                path = parts.path[: parts.path.rfind("/")] or "/"
            ends = None
            if "max-age" in have:
                try:
                    ends = _time.time() + int(have["max-age"])
                except ValueError:
                    continue
            elif "expires" in have:
                ends = _moment(have["expires"])
            self._put(_Cookie(name.strip(), value.strip(), domain or host, path, "secure" in have, ends))
        now = _time.time()
        self._all = [one for one in self._all if one.ends is None or one.ends > now]

    def _line(self, url):
        parts = urlsplit(url)
        host = (parts.hostname or "").lower()
        going = [one for one in self._all if one.goes_to(host, parts.path or "/", parts.scheme == "https")]
        going.sort(key=lambda one: len(one.path), reverse=True)
        return "; ".join(f"{one.name}={one.value}" for one in going)


class Request:
    def __init__(self, method, url, *, params=None, headers=None, cookies=None, content=None, data=None, json=None):
        self.method = method.upper()
        self.url = _with_params(url, params)
        self.headers = Headers(headers)
        self.content = b""
        kind = None
        if content is not None:
            self.content = content.encode("utf-8") if isinstance(content, str) else bytes(content)
        elif data is not None:
            if not isinstance(data, dict):
                __depyler_stop__("httpx stand-in: data= that is not a dict")
            self.content = urlencode(_pairs(data)).encode("utf-8")
            kind = "application/x-www-form-urlencoded" if data else None
        elif json is not None:
            self.content = _json.dumps(json, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode("utf-8")
            kind = "application/json"
        if kind and "Content-Type" not in self.headers:
            self.headers["Content-Type"] = kind
        if cookies is not None and "Cookie" not in self.headers:
            line = Cookies(cookies)._line(self.url)
            if line:
                self.headers["Cookie"] = line

    def __repr__(self):
        return f"<Request({self.method!r}, {self.url!r})>"


def _plain(value):
    if value is True:
        return "true"
    if value is False:
        return "false"
    if value is None:
        return ""
    return str(value)


def _pairs(given):
    pairs = []
    for name, value in given.items() if isinstance(given, dict) else given:
        if isinstance(value, (list, tuple)):
            for one in value:
                pairs.append((str(name), _plain(one)))
        else:
            pairs.append((str(name), _plain(value)))
    return pairs


def _with_params(url, params):
    url = quote(str(url), safe="!#$%&'()*+,/:;=?@[]~\\^|")
    if params is None:
        return url
    bare, hash_sign, fragment = url.partition("#")
    bare = bare.partition("?")[0]
    asked = urlencode(_pairs(params))
    return bare + ("?" + asked if asked else "") + hash_sign + fragment


class Response:
    def __init__(self, status_code, *, headers=None, content=None, request=None):
        self.status_code = status_code
        self.headers = Headers(headers)
        self.history = []
        self.reason_phrase = ""
        self.http_version = "HTTP/1.1"
        self.is_closed = content is not None
        self.is_stream_consumed = content is not None
        self._content = content
        self._request = request
        self._open = None

    @property
    def request(self):
        if self._request is None:
            raise RuntimeError("The request instance has not been set on this response.")
        return self._request

    @property
    def url(self):
        return self.request.url

    @property
    def content(self):
        if self._content is None:
            raise ResponseNotRead()
        return self._content

    @property
    def encoding(self):
        for piece in str(self.headers.get("content-type", "")).split(";")[1:]:
            name, _, value = piece.partition("=")
            if name.strip().lower() == "charset":
                return value.strip().strip("\"'")
        return "utf-8"

    def _text(self, data):
        name = str(self.encoding).lower().replace("_", "-")
        if name in ("utf-8", "utf8"):
            return data.decode("utf-8", "replace")
        if name in ("iso-8859-1", "latin-1", "latin1"):
            return data.decode("latin-1")
        if name in ("us-ascii", "ascii"):
            return data.decode("ascii", "replace")
        __depyler_stop__(f"httpx stand-in: text in {name}")

    @property
    def text(self):
        return self._text(self.content)

    def json(self):
        return _json.loads(self.content)

    @property
    def cookies(self):
        found = Cookies()
        found._take(self.url, self.headers.get_list("set-cookie"))
        return found

    @property
    def is_informational(self):
        return 100 <= self.status_code <= 199

    @property
    def is_success(self):
        return 200 <= self.status_code <= 299

    @property
    def is_redirect(self):
        return 300 <= self.status_code <= 399

    @property
    def is_client_error(self):
        return 400 <= self.status_code <= 499

    @property
    def is_server_error(self):
        return 500 <= self.status_code <= 599

    @property
    def is_error(self):
        return 400 <= self.status_code <= 599

    @property
    def has_redirect_location(self):
        return self.status_code in (301, 302, 303, 307, 308) and "location" in self.headers

    def raise_for_status(self):
        request = self._request
        if request is None:
            raise RuntimeError("Cannot call `raise_for_status` as the request instance has not been set on this response.")
        if self.is_success:
            return self
        kinds = {1: "Informational response", 3: "Redirect response", 4: "Client error", 5: "Server error"}
        kind = kinds.get(self.status_code // 100, "Invalid status code")
        message = f"{kind} '{self.status_code} {self.reason_phrase}' for url '{self.url}'\n"
        if self.has_redirect_location:
            message += f"Redirect location: '{self.headers['location']}'\n"
        message += f"For more information check: https://developer.mozilla.org/en-US/docs/Web/HTTP/Status/{self.status_code}"
        raise HTTPStatusError(message, request=request, response=self)

    def _begin(self):
        if self.is_stream_consumed:
            raise StreamConsumed()
        if self.is_closed:
            raise StreamClosed()
        self.is_stream_consumed = True

    def _next(self, lines):
        try:
            piece = self._open.readline() if lines else self._open.read(65536)
            left = self._open.length
            if not piece and left:
                whole = int(self.headers["content-length"])
                text = f"peer closed connection without sending complete message body (received {whole - left} bytes, expected {whole})"
                raise RemoteProtocolError(text, request=self._request)
            return piece
        except TimeoutError as problem:
            raise ReadTimeout(str(problem), request=self._request) from problem
        except OSError as problem:
            raise ReadError(str(problem), request=self._request) from problem
        except IncompleteRead as problem:
            text = "peer closed connection without sending complete message body (incomplete chunked read)"
            raise RemoteProtocolError(text, request=self._request) from problem

    def read(self):
        if self._content is None:
            self._begin()
            pieces = []
            while True:
                piece = self._next(False)
                if not piece:
                    break
                pieces.append(piece)
            self._content = b"".join(pieces)
            self.close()
        return self._content

    def iter_bytes(self):
        if self._content is not None:
            if self._content:
                yield self._content
            return
        self._begin()
        while True:
            piece = self._next(True)
            if not piece:
                break
            yield piece
        self.close()

    def iter_lines(self):
        if self._content is not None:
            for line in self.text.splitlines():
                yield line
            return
        self._begin()
        while True:
            piece = self._next(True)
            if not piece:
                break
            for line in self._text(piece).splitlines():
                yield line
        self.close()

    def iter_text(self):
        if self._content is not None:
            if self._content:
                yield self.text
            return
        self._begin()
        while True:
            piece = self._next(True)
            if not piece:
                break
            yield self._text(piece)
        self.close()

    def close(self):
        if not self.is_closed:
            self.is_closed = True
            if self._open is not None:
                self._open.close()

    def __repr__(self):
        return f"<Response [{self.status_code} {self.reason_phrase}]>"


def _origin(url):
    parts = urlsplit(url)
    return (parts.scheme, parts.hostname, parts.port or {"http": 80, "https": 443}.get(parts.scheme))


def _send_once(request, limit):
    scheme = urlsplit(request.url).scheme
    if scheme not in ("http", "https"):
        if not scheme:
            raise UnsupportedProtocol("Request URL is missing an 'http://' or 'https://' protocol.", request=request)
        raise UnsupportedProtocol(f"Request URL has an unsupported protocol '{scheme}://'.", request=request)
    body = request.content if request.content else None
    asked = _Asked(request.url, data=body, headers=dict(request.headers._list), method=request.method)
    try:
        answer = __depyler_ask__(asked, limit)
    except URLError as problem:
        if isinstance(problem.reason, TimeoutError):
            raise ConnectTimeout(str(problem.reason), request=request) from problem
        raise ConnectError(str(problem.reason), request=request) from problem
    except TimeoutError as problem:
        raise ReadTimeout(str(problem), request=request) from problem
    except ConnectionError as problem:
        if str(problem) == "Remote end closed connection without response":
            raise RemoteProtocolError("Server disconnected without sending a response.", request=request) from problem
        raise ReadError(str(problem), request=request) from problem
    response = Response(answer.status, headers=answer.headers.items(), request=request)
    response.reason_phrase = answer.reason
    response._open = answer
    return response


class _Streaming:
    def __init__(self, client, request, auth, timeout, follow_redirects):
        self._client = client
        self._request = request
        self._auth = auth
        self._timeout = timeout
        self._follow = follow_redirects
        self._response = None

    def __enter__(self):
        self._response = self._client.send(self._request, stream=True, auth=self._auth, timeout=self._timeout, follow_redirects=self._follow)
        return self._response

    def __exit__(self, kind, problem, trace):
        if self._response is not None:
            self._response.close()


class Client:
    def __init__(self, *, auth=None, params=None, headers=None, cookies=None, timeout=5.0, follow_redirects=False, max_redirects=20, base_url=""):
        self.headers = Headers([("Accept", "*/*"), ("User-Agent", "python-httpx/" + __version__)])
        if headers is not None:
            self.headers._update(headers)
        self.cookies = Cookies(cookies)
        self.follow_redirects = follow_redirects
        self.max_redirects = max_redirects
        self.is_closed = False
        self._auth = auth
        self._params = params
        self._timeout = Timeout(timeout)
        self._base = str(base_url)

    def __enter__(self):
        return self

    def __exit__(self, kind, problem, trace):
        self.close()

    def close(self):
        self.is_closed = True

    def _whole(self, url):
        url = str(url)
        if not self._base or urlsplit(url).scheme:
            return url
        return self._base.rstrip("/") + "/" + url.lstrip("/")

    def build_request(self, method, url, *, params=None, content=None, data=None, json=None, headers=None, cookies=None):
        all_headers = Headers(self.headers)
        if headers is not None:
            all_headers._update(headers)
        asked = params
        if self._params is not None:
            asked = _pairs(self._params)
            if params is not None:
                given = _pairs(params)
                names = [name for name, _ in given]
                asked = [pair for pair in asked if pair[0] not in names] + given
        whole = self._whole(url)
        jar = Cookies(self.cookies)
        if cookies is not None:
            for name, value in Cookies(cookies).items():
                jar.set(name, value)
        return Request(method, whole, params=asked, headers=all_headers, cookies=jar, content=content, data=data, json=json)

    def send(self, request, *, stream=False, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        if self.is_closed:
            raise RuntimeError("Cannot send a request, as the client has been closed.")
        login = self._auth if isinstance(auth, _ClientDefault) else auth
        if login is not None:
            if not isinstance(login, tuple):
                __depyler_stop__("httpx stand-in: auth= that is not a name and a password")
            name, word = login
            request.headers["Authorization"] = "Basic " + b64encode(f"{name}:{word}".encode("utf-8")).decode("ascii")
        limits = self._timeout if isinstance(timeout, _ClientDefault) else Timeout(timeout)
        follow = self.follow_redirects if isinstance(follow_redirects, _ClientDefault) else bool(follow_redirects)
        history = []
        while True:
            if len(history) > self.max_redirects:
                raise TooManyRedirects("Exceeded maximum allowed redirects.", request=request)
            response = _send_once(request, limits.read)
            self.cookies._take(request.url, response.headers.get_list("set-cookie"))
            response.history = list(history)
            if not (follow and response.has_redirect_location):
                break
            response.read()
            history.append(response)
            request = self._redirected(request, response)
        if not stream:
            response.read()
        return response

    def _redirected(self, request, response):
        method = request.method
        code = response.status_code
        if (code in (302, 303) and method != "HEAD") or (code == 301 and method == "POST"):
            method = "GET"
        url = urljoin(request.url, response.headers["location"])
        headers = Headers(request.headers)
        was = _origin(request.url)
        now = _origin(url)
        if was != now and not (was[1] == now[1] and was[0] == "http" and now[0] == "https" and was[2] == 80 and now[2] == 443):
            headers._drop("Authorization")
        content = None
        if method != request.method:
            headers._drop("Content-Length")
            headers._drop("Transfer-Encoding")
        elif request.content:
            content = request.content
        headers._drop("Cookie")
        return Request(method, url, headers=headers, cookies=self.cookies, content=content)

    def request(self, method, url, *, params=None, content=None, data=None, json=None, headers=None, cookies=None, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        request = self.build_request(method, url, params=params, content=content, data=data, json=json, headers=headers, cookies=cookies)
        return self.send(request, auth=auth, timeout=timeout, follow_redirects=follow_redirects)

    def stream(self, method, url, *, params=None, content=None, data=None, json=None, headers=None, cookies=None, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        request = self.build_request(method, url, params=params, content=content, data=data, json=json, headers=headers, cookies=cookies)
        return _Streaming(self, request, auth, timeout, follow_redirects)

    def get(self, url, *, params=None, headers=None, cookies=None, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        return self.request("GET", url, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)

    def head(self, url, *, params=None, headers=None, cookies=None, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        return self.request("HEAD", url, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)

    def delete(self, url, *, params=None, headers=None, cookies=None, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        return self.request("DELETE", url, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)

    def post(self, url, *, content=None, data=None, json=None, params=None, headers=None, cookies=None, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        return self.request("POST", url, content=content, data=data, json=json, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)

    def put(self, url, *, content=None, data=None, json=None, params=None, headers=None, cookies=None, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        return self.request("PUT", url, content=content, data=data, json=json, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)

    def patch(self, url, *, content=None, data=None, json=None, params=None, headers=None, cookies=None, auth=USE_CLIENT_DEFAULT, timeout=USE_CLIENT_DEFAULT, follow_redirects=USE_CLIENT_DEFAULT):
        return self.request("PATCH", url, content=content, data=data, json=json, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)


def request(method, url, *, params=None, content=None, data=None, json=None, headers=None, cookies=None, auth=None, timeout=5.0, follow_redirects=False):
    with Client(cookies=cookies, timeout=timeout) as client:
        return client.request(method, url, params=params, content=content, data=data, json=json, headers=headers, auth=auth, follow_redirects=follow_redirects)


def stream(method, url, *, params=None, content=None, data=None, json=None, headers=None, cookies=None, auth=None, timeout=5.0, follow_redirects=False):
    client = Client(cookies=cookies, timeout=timeout)
    return client.stream(method, url, params=params, content=content, data=data, json=json, headers=headers, auth=auth, follow_redirects=follow_redirects)


def get(url, *, params=None, headers=None, cookies=None, auth=None, timeout=5.0, follow_redirects=False):
    return request("GET", url, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)


def head(url, *, params=None, headers=None, cookies=None, auth=None, timeout=5.0, follow_redirects=False):
    return request("HEAD", url, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)


def delete(url, *, params=None, headers=None, cookies=None, auth=None, timeout=5.0, follow_redirects=False):
    return request("DELETE", url, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)


def post(url, *, content=None, data=None, json=None, params=None, headers=None, cookies=None, auth=None, timeout=5.0, follow_redirects=False):
    return request("POST", url, content=content, data=data, json=json, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)


def put(url, *, content=None, data=None, json=None, params=None, headers=None, cookies=None, auth=None, timeout=5.0, follow_redirects=False):
    return request("PUT", url, content=content, data=data, json=json, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)


def patch(url, *, content=None, data=None, json=None, params=None, headers=None, cookies=None, auth=None, timeout=5.0, follow_redirects=False):
    return request("PATCH", url, content=content, data=data, json=json, params=params, headers=headers, cookies=cookies, auth=auth, timeout=timeout, follow_redirects=follow_redirects)
