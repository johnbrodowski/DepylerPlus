"""Built-in stand-in for `dateutil.tz`: `gettz` gives a zone that can be kept and
passed around. Time zone rules are not built in, so anything that needs them
stops the program."""


class tzfile:
    def __init__(self, name):
        self._name = name

    def _refuse(self, what):
        __depyler_stop__(f"dateutil.tz stand-in: {what} of a time zone is not supported ({self._name})")

    def utcoffset(self, when):
        self._refuse("utcoffset")

    def dst(self, when):
        self._refuse("dst")

    def tzname(self, when):
        self._refuse("tzname")

    def fromutc(self, when):
        self._refuse("fromutc")

    def is_ambiguous(self, when):
        self._refuse("is_ambiguous")

    def __repr__(self):
        self._refuse("repr")

    def __eq__(self, other):
        # one zone is one object; whether two zones are equal needs their rules
        if self is other:
            return True
        self._refuse("comparing")


_ZONES = [
    "UTC", "Etc/GMT", "Etc/UTC",
    "America/Chicago", "America/Denver", "America/Los_Angeles", "America/New_York",
    "Asia/Kolkata",
    "Australia/Adelaide", "Australia/Darwin", "Australia/Perth", "Australia/Sydney",
    "Europe/Berlin", "Europe/Helsinki", "Europe/London", "Europe/Moscow",
]
_made = {}


def gettz(name):
    if name not in _ZONES:
        # the real one gives None for an unknown name, which cannot be told apart here
        __depyler_stop__(f"dateutil.tz stand-in: gettz({name!r}) is not supported")
    if name not in _made:
        _made[name] = tzfile(name)
    return _made[name]
