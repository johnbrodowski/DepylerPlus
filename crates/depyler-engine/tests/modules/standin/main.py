import dateutil.tz
from dateutil import tz
from typing import TYPE_CHECKING

from typing_extensions import Optional, final


@final
class Zones:
    def __init__(self):
        self.named = dict(
            AEST=dateutil.tz.gettz("Australia/Sydney"),
            EST=tz.gettz("America/New_York"),
            UTC=tz.gettz("UTC"),
        )


class Chain:
    def add(self) -> "Optional[Chain]":
        return self


chain = Chain()
print(chain.add() is chain)
zones = Zones()
print(sorted(zones.named))
print(zones.named["AEST"] is dateutil.tz.gettz("Australia/Sydney"))
print(zones.named["AEST"] == zones.named["AEST"])
print(zones.named["UTC"] is not None, bool(zones.named["EST"]))
