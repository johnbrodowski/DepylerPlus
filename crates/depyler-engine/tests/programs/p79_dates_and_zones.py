from __future__ import annotations
import datetime as dt
import time
from datetime import date, datetime, timedelta, timezone


def show(*parts):
    print(" | ".join(str(p) for p in parts))


a = datetime(2026, 8, 22, 16, 0)
b = datetime(2026, 8, 22, 16, 0, 5, 1200, tzinfo=timezone.utc)
show(a, b, repr(a), repr(b), a.isoformat(), b.isoformat(sep=" ", timespec="milliseconds"))
show(a + timedelta(days=3, hours=-20), a - timedelta(weeks=1, minutes=1.5), timedelta(1) + a)
d = datetime(2026, 9, 1, 3) - a
show(d, repr(d), d.days, d.seconds, d.total_seconds(), -d, d * 2, d / 2, d / timedelta(hours=1), d // timedelta(days=1), abs(-d), bool(timedelta()))
show(timedelta(seconds=-1), repr(timedelta(seconds=-1)), repr(timedelta(0)), timedelta(days=1), timedelta(milliseconds=1.5))
show(a < a + timedelta(1), a == datetime(2026, 8, 22, 16), b == a, max(a, a - timedelta(1)))
try:
    print(a < b)
except TypeError as e:
    print("TypeError", e)
try:
    print(a - b)
except TypeError as e:
    print("TypeError", e)
for text in ["2026-08-22", "2026-08-22T10:11", "2026-08-22 10:11:12.5", "20260822T101112+0530", "2026-08-22T10:11:12.123456-07:00", "2026-08-22T10:11:12Z", "nope", "2026-13-01", "2026-08-22T25:00", "2026-08-22T10:1"]:
    try:
        x = datetime.fromisoformat(text)
        show(text, x, x.tzinfo, x.utcoffset())
    except ValueError as e:
        print("ValueError", e)
c = datetime.fromisoformat("2026-08-22T10:11:12.123456-07:00")
show(c.astimezone(timezone.utc), c.astimezone(timezone(timedelta(hours=5, minutes=30), "IST")).strftime("%Y %z %Z %f %j %a"), c.timestamp(), c.tzname())
show(c.replace(microsecond=0).isoformat().replace("-07:00", "Z"), c.replace(tzinfo=None), c.replace(year=2024, day=29, month=2))
show(datetime.fromtimestamp(1700000000.25, timezone.utc), datetime.fromtimestamp(1700000000.25).timestamp())
show(date(2026, 1, 31) + timedelta(days=1), date(2026, 3, 1) - date(2026, 2, 1), date.fromisoformat("2026-02-03").weekday(), a.date(), repr(a.date()), date(2026, 1, 1).isoweekday())
now = datetime.now(timezone.utc)
later = datetime.now(timezone.utc)
show(later >= now, (later - now) < timedelta(seconds=5), now.tzinfo is not None, abs(now.timestamp() - time.time()) < 5, date.today() == datetime.now().date())
show(f"{a:%Y-%m-%d %H:%M}", f"{a}", datetime.strptime("2026-01-02 03:04:05.6 +0200", "%Y-%m-%d %H:%M:%S.%f %z"), datetime.strptime("Jan 5 2026 03:07 PM", "%b %d %Y %I:%M %p"))
show(isinstance(a, datetime), {a: 1}[datetime(2026, 8, 22, 16)], sorted([date(2026, 1, 2), date(2025, 1, 2)]), datetime.min, dt.datetime.max, dt.timezone.utc)


def reference(items: list[datetime]) -> datetime | None:
    return max(items) if items else None


r = reference([a, a + timedelta(hours=1)])
show(r, reference([]), (r - a).total_seconds() if r else 0)
try:
    datetime(2026, 2, 30)
except ValueError as e:
    print(e)
try:
    print(datetime.max + timedelta(days=1))
except OverflowError as e:
    print("OverflowError", e)
